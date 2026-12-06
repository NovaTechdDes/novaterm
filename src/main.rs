//! NovaTerm: terminal ligera para Linux y Windows, pensada para Claude Code.
//!
//! - Dibujo 100 % por CPU (softbuffer), sin GPU.
//! - Solo redibuja cuando algo cambia: en reposo no consume CPU.
//! - Pestañas, copiar/pegar, historial y un botón para abrir Claude Code.

// En Windows (release) no abrir una consola extra junto a la ventana.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod blocks;
mod colors;
mod copy;
mod cwd;
mod font;
mod input;
mod links;
mod paste;
mod render;
mod search;
mod session;
mod update;

use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use alacritty_terminal::event::Event as TermEvent;
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::vte::ansi::NamedColor;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{CursorIcon, Icon, Window, WindowId};

use crate::colors::Palette;
use crate::font::Fonts;
use crate::links::Link;
use crate::render::{Frame, TabBar};
use crate::session::{Session, TermSize, UserEvent};

/// Tamaño de letra base en píxeles lógicos.
const FONT_PX: f32 = 15.0;
/// Margen alrededor del texto en píxeles lógicos.
const PADDING: f64 = 6.0;
const APP_NAME: &str = "NovaTerm";
/// Icono de la ventana: 64x64 RGBA sin cabecera (lo genera assets/icon/make_icon.py).
const ICON_RGBA: &[u8] = include_bytes!("../assets/icon/icon-64.rgba");

fn window_icon() -> Option<Icon> {
    Icon::from_rgba(ICON_RGBA.to_vec(), 64, 64).ok()
}

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Tab(usize),
    Close(usize),
    Plus,
    Claude,
    Codex,
    Update,
    Nothing,
}

struct Gfx {
    window: Arc<Window>,
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
    // El contexto debe vivir tanto como la superficie.
    _context: softbuffer::Context<Arc<Window>>,
}

/// Los números de pestaña no se repiten entre ventanas.
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Una ventana con sus pestañas.
struct Win {
    proxy: EventLoopProxy<UserEvent>,
    gfx: Option<Gfx>,
    fonts: Fonts,
    palette: Palette,
    font_px: f32,
    scale: f64,
    sessions: Vec<Session>,
    active: usize,
    mods: ModifiersState,
    mouse: (f64, f64),
    left_down: bool,
    /// Posición de la pestaña que se está arrastrando.
    drag_tab: Option<usize>,
    last_click: Option<(Instant, u8)>,
    hover: Hit,
    mouse_inside: bool,
    /// Enlace bajo el ratón (se resalta).
    hover_link: Option<Link>,
    focused: bool,
    scroll_acc: f64,
    /// Próximo paso del desplazamiento automático al arrastrar una selección
    /// por encima o por debajo de la terminal.
    autoscroll: Option<Instant>,
    clipboard: Option<arboard::Clipboard>,
    update: update::Status,
    /// Pestaña que se soltó fuera: `App` la pasa a una ventana nueva.
    detach: Option<usize>,
    /// Ya no quedan pestañas: `App` cierra la ventana.
    closed: bool,
    saved_selection: Option<(u64, Selection)>,
    search: Option<search::Search>,
}

impl Win {
    fn new(proxy: EventLoopProxy<UserEvent>) -> Self {
        Win {
            proxy,
            gfx: None,
            fonts: Fonts::new(FONT_PX),
            palette: Palette::new(),
            font_px: FONT_PX,
            scale: 1.0,
            sessions: Vec::new(),
            active: 0,
            mods: ModifiersState::empty(),
            mouse: (0.0, 0.0),
            left_down: false,
            drag_tab: None,
            last_click: None,
            hover: Hit::Nothing,
            mouse_inside: false,
            hover_link: None,
            focused: true,
            scroll_acc: 0.0,
            autoscroll: None,
            clipboard: arboard::Clipboard::new().ok(),
            update: update::Status::Idle,
            detach: None,
            closed: false,
            saved_selection: None,
            search: None,
        }
    }

    // ---------- Geometría ----------

    fn padding(&self) -> usize {
        (PADDING * self.scale).round() as usize
    }

    fn window_px(&self) -> (usize, usize) {
        self.gfx.as_ref().map_or((800, 600), |g| {
            let s = g.window.inner_size();
            (s.width as usize, s.height as usize)
        })
    }

    fn tab_bar(&self) -> TabBar {
        TabBar::layout(self.sessions.len(), self.window_px().0, &self.fonts, self.update.label().as_deref())
    }

    fn grid_size(&self) -> TermSize {
        let (w, h) = self.window_px();
        let pad = self.padding();
        let bar = self.tab_bar().height;
        TermSize {
            cols: (w.saturating_sub(2 * pad) / self.fonts.cell_w).max(2),
            rows: (h.saturating_sub(bar + 2 * pad) / self.fonts.cell_h).max(1),
        }
    }

    /// Convierte una posición del ratón en (columna, fila visible, lado de la celda).
    fn cell_at(&self, x: f64, y: f64) -> (usize, usize, Side) {
        let pad = self.padding() as f64;
        let top = (self.tab_bar().height + self.padding()) as f64;
        let size = self.grid_size();
        let fx = ((x - pad) / self.fonts.cell_w as f64).max(0.0);
        let fy = ((y - top) / self.fonts.cell_h as f64).max(0.0);
        let col = (fx as usize).min(size.cols - 1);
        let row = (fy as usize).min(size.rows - 1);
        let side = if fx.fract() < 0.5 { Side::Left } else { Side::Right };
        (col, row, side)
    }

    fn hit_test(&self, x: f64, y: f64) -> Hit {
        let bar = self.tab_bar();
        if y >= bar.height as f64 {
            return Hit::Nothing;
        }
        let x = x as usize;
        let inside = |(bx, bw): (usize, usize)| x >= bx && x < bx + bw;
        for (i, &(tx, tw)) in bar.tabs.iter().enumerate() {
            if inside((tx, tw)) {
                return if x >= tx + tw - bar.close_w { Hit::Close(i) } else { Hit::Tab(i) };
            }
        }
        if inside(bar.plus) {
            Hit::Plus
        } else if bar.update.is_some_and(inside) {
            Hit::Update
        } else if inside(bar.claude) {
            Hit::Claude
        } else if inside(bar.codex) {
            Hit::Codex
        } else {
            Hit::Nothing
        }
    }

    fn request_redraw(&self) {
        if let Some(g) = &self.gfx {
            g.window.request_redraw();
        }
    }

    fn update_title(&self) {
        if let (Some(g), Some(s)) = (&self.gfx, self.sessions.get(self.active)) {
            g.window.set_title(&format!("{} — {APP_NAME}", s.title));
        }
    }

    // ---------- Pestañas ----------

    fn new_tab(&mut self, app: Option<&'static str>) {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        // Se calcula el tamaño contando la pestaña nueva (la barra puede cambiar).
        let size = self.grid_size();
        // La terminal nueva se abre en la carpeta de la pestaña activa.
        let dir = self.sessions.get(self.active).and_then(Session::cwd);
        match Session::spawn(id, self.proxy.clone(), size, self.fonts.cell_w, self.fonts.cell_h, dir) {
            Ok(mut s) => {
                if let Some(app) = app {
                    s.title = app.into();
                    // La shell lee esto en cuanto arranca.
                    s.write(format!("{app}\r").into_bytes());
                }
                self.sessions.push(s);
                self.active = self.sessions.len() - 1;
            }
            Err(e) => eprintln!("No se pudo iniciar la shell: {e}"),
        }
        self.update_title();
        self.request_redraw();
    }

    fn close_tab(&mut self, index: usize) {
        if index >= self.sessions.len() {
            return;
        }
        self.sessions.remove(index);
        // Las posiciones cambiaron: se cancela el arrastre en curso.
        self.drag_tab = None;
        if self.sessions.is_empty() {
            self.closed = true;
            return;
        }
        if self.active >= index && self.active > 0 {
            self.active -= 1;
        }
        self.update_title();
        self.request_redraw();
    }

    fn switch_tab(&mut self, delta: isize) {
        let n = self.sessions.len() as isize;
        if n > 0 {
            self.active = ((self.active as isize + delta).rem_euclid(n)) as usize;
            self.update_title();
            self.request_redraw();
        }
    }

    /// Mueve una pestaña de la posición `from` a la posición `to`.
    fn move_tab(&mut self, from: usize, to: usize) {
        let n = self.sessions.len();
        if from == to || from >= n || to >= n {
            return;
        }
        // Se recuerda qué pestaña estaba activa, porque su posición puede cambiar.
        let active_id = self.sessions[self.active].id;
        let session = self.sessions.remove(from);
        self.sessions.insert(to, session);
        if let Some(i) = self.sessions.iter().position(|s| s.id == active_id) {
            self.active = i;
        }
        self.request_redraw();
    }

    /// Posición de pestaña que corresponde a la coordenada `x` (todas miden lo mismo).
    fn tab_slot_at(&self, x: f64) -> usize {
        let bar = self.tab_bar();
        let tab_w = bar.tabs.first().map_or(1, |&(_, w)| w.max(1));
        // Un `x` negativo (ratón fuera de la ventana) se convierte en 0.
        (x as usize / tab_w).min(bar.tabs.len().saturating_sub(1))
    }

    /// Si al soltar aquí la pestaña arrastrada hay que abrir una ventana nueva.
    fn drop_detaches(&self) -> bool {
        // Con una sola pestaña, la ventana nueva sería igual a esta.
        let Some(g) = self.gfx.as_ref().filter(|_| self.sessions.len() > 1) else { return false };
        let (x, y) = self.mouse;
        let (w, h) = self.window_px();
        let bar = self.tab_bar().height as f64;
        // Un poco de margen, para no separarla por un movimiento sin querer.
        let m = bar / 2.0;
        if x < -m || y < -m || x > w as f64 + m || y > h as f64 + m {
            return true;
        }
        // Maximizada no hay "afuera": alcanza con bajar la pestaña hasta el texto.
        (g.window.is_maximized() || g.window.fullscreen().is_some()) && y > 3.0 * bar
    }

    /// Saca una pestaña de esta ventana sin cerrar su shell.
    fn take_tab(&mut self, index: usize) -> Session {
        let session = self.sessions.remove(index);
        self.drag_tab = None;
        if self.active >= index && self.active > 0 {
            self.active -= 1;
        }
        self.update_title();
        self.request_redraw();
        session
    }

    fn resize_all(&mut self) {
        if let Some(search) = self.search.as_mut() { search.invalidate(); }
        let size = self.grid_size();
        let (cw, ch) = (self.fonts.cell_w, self.fonts.cell_h);
        for s in &mut self.sessions {
            s.resize(size, cw, ch);
        }
        self.request_redraw();
    }

    fn set_font_px(&mut self, px: f32) {
        self.font_px = px.clamp(8.0, 40.0);
        self.fonts.set_size(self.font_px * self.scale as f32);
        self.resize_all();
    }

    // ---------- Portapapeles ----------

    fn copy_selection(&mut self) {
        let Some(s) = self.sessions.get(self.active) else { return };
        let text = copy::selection_text(&s.term.lock());
        if let (Some(text), Some(cb)) = (text, self.clipboard.as_mut()) {
            if !text.is_empty() {
                let _ = cb.set_text(text);
                // Una selección copiada queda fija, aunque falte el evento de soltar.
                self.left_down = false;
                self.autoscroll = None;
            }
        }
    }

    fn clear_saved_selection(&mut self, id: u64) {
        if self.saved_selection.as_ref().is_some_and(|(saved_id, _)| *saved_id == id) {
            self.saved_selection = None;
        }
    }

    fn save_selection_on_focus_loss(&mut self) {
        self.saved_selection = self.sessions.get(self.active).and_then(|s| {
            s.term.lock().selection.clone().map(|selection| (s.id, selection))
        });
    }

    fn restore_selection_on_focus_gain(&mut self) {
        let Some((id, selection)) = self.saved_selection.take() else { return };
        if let Some(session) = self.sessions.iter().find(|s| s.id == id) {
            let mut term = session.term.lock();
            if term.selection.is_none() {
                term.selection = Some(selection);
            }
        }
    }

    /// Pega lo que haya en el portapapeles: texto, archivos copiados (su ruta) o una
    /// imagen (se guarda como PNG y se pega su ruta). Devuelve `false` si no pegó nada.
    fn paste(&mut self) -> bool {
        let Some(cb) = self.clipboard.as_mut() else { return false };
        // El texto va primero: Excel o Word copian texto e imagen a la vez.
        let text = if let Some(text) = cb.get_text().ok().filter(|t| !t.is_empty()) {
            text
        } else if let Some(files) = cb.get().file_list().ok().filter(|f| !f.is_empty()) {
            files.iter().map(|p| paste::quote_path(p)).collect()
        } else if let Ok(img) = cb.get_image() {
            match paste::save_png(img.width, img.height, &img.bytes) {
                Ok(path) => paste::quote_path(&path),
                Err(e) => {
                    eprintln!("No se pudo guardar la imagen: {e}");
                    return false;
                }
            }
        } else {
            return false;
        };
        self.paste_text(&text);
        true
    }

    fn paste_text(&mut self, text: &str) {
        let Some(s) = self.sessions.get(self.active) else { return };
        let bracketed = {
            let mut term = s.term.lock();
            term.scroll_display(Scroll::Bottom);
            term.mode().contains(TermMode::BRACKETED_PASTE)
        };
        s.write(input::paste_bytes(text, bracketed));
    }

    // ---------- Eventos de la terminal ----------

    fn on_term_event(&mut self, id: u64, event: TermEvent) {
        let Some(index) = self.sessions.iter().position(|s| s.id == id) else { return };
        let is_active = index == self.active;
        match event {
            TermEvent::Wakeup => {
                if is_active {
                    if let Some(search) = self.search.as_mut() { search.invalidate(); }
                    self.request_redraw();
                }
            }
            TermEvent::Title(title) => {
                self.sessions[index].title = title;
                self.update_title();
                self.request_redraw();
            }
            TermEvent::ResetTitle => {
                self.sessions[index].title = "terminal".into();
                self.update_title();
                self.request_redraw();
            }
            TermEvent::PtyWrite(text) => self.sessions[index].write(text.into_bytes()),
            TermEvent::ClipboardStore(_, text) => {
                if let Some(cb) = self.clipboard.as_mut() {
                    let _ = cb.set_text(text);
                }
            }
            TermEvent::ClipboardLoad(_, format) => {
                let text = self.clipboard.as_mut().and_then(|c| c.get_text().ok()).unwrap_or_default();
                self.sessions[index].write(format(&text).into_bytes());
            }
            TermEvent::ColorRequest(i, format) => {
                let rgb = {
                    let term = self.sessions[index].term.lock();
                    self.palette.rgb(i, term.colors())
                };
                self.sessions[index].write(format(rgb).into_bytes());
            }
            TermEvent::TextAreaSizeRequest(format) => {
                let ws = session::window_size(self.grid_size(), self.fonts.cell_w, self.fonts.cell_h);
                self.sessions[index].write(format(ws).into_bytes());
            }
            TermEvent::ChildExit(_) | TermEvent::Exit => self.close_tab(index),
            _ => {}
        }
    }

    // ---------- Actualizaciones ----------

    fn start_update(&mut self) {
        if let update::Status::Available(tag) | update::Status::Failed(tag) = &self.update {
            let tag = tag.clone();
            self.update = update::Status::Installing(tag.clone());
            update::start_install(tag, self.proxy.clone());
            self.request_redraw();
        }
    }

    // ---------- Búsqueda ----------

    fn find_text(&mut self, direction: Direction) {
        if let (Some(search), Some(session)) = (self.search.as_mut(), self.sessions.get(self.active)) {
            let mut term = session.term.lock();
            search.find(&term, direction);
            if let Some(found) = &search.current { term.scroll_to_point(*found.start()); }
        }
        self.request_redraw();
    }

    fn search_key(&mut self, event: &winit::event::KeyEvent, ctrl: bool, shift: bool, alt: bool) {
        let Some(search) = self.search.as_mut() else { return };
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => { self.search = None; self.request_redraw(); return; }
            Key::Named(NamedKey::Enter) => { self.find_text(if shift { Direction::Left } else { Direction::Right }); return; }
            Key::Named(NamedKey::Backspace) => { search.query.pop(); }
            Key::Character(text) if ctrl && !alt && text.eq_ignore_ascii_case("v") => {
                if let Some(text) = self.clipboard.as_mut().and_then(|clipboard| clipboard.get_text().ok()) {
                    let libre = 256usize.saturating_sub(search.query.chars().count());
                    search.query.extend(text.chars().filter(|c| !c.is_control()).take(libre));
                }
            }
            _ if !ctrl && !alt => {
                if let Some(text) = &event.text {
                    let libre = 256usize.saturating_sub(search.query.chars().count());
                    search.query.extend(text.chars().filter(|c| !c.is_control()).take(libre));
                }
            }
            _ => return,
        }
        search.compile();
        self.find_text(Direction::Left);
    }

    // ---------- Teclado ----------

    fn on_key(&mut self, event: winit::event::KeyEvent) {
        if event.state != ElementState::Pressed {
            return;
        }
        let (ctrl, shift, alt) = (self.mods.control_key(), self.mods.shift_key(), self.mods.alt_key());
        let ch = match &event.logical_key {
            Key::Character(s) => s.chars().next().map(|c| c.to_ascii_lowercase()),
            _ => None,
        };

        let session_id = self.sessions.get(self.active).map(|session| session.id);
        if self.search.as_ref().is_some_and(|search| Some(search.session_id) != session_id) { self.search = None; }
        if ctrl && !shift && !alt && ch == Some('f') {
            if !event.repeat && self.search.is_none() { self.search = session_id.map(search::Search::new); }
            return self.request_redraw();
        }
        if self.search.is_some() {
            if ctrl && !alt && matches!(event.logical_key, Key::Named(NamedKey::Tab)) {
                self.search = None;
                return self.switch_tab(if shift { -1 } else { 1 });
            }
            return self.search_key(&event, ctrl, shift, alt);
        }

        // Atajos propios de la aplicación.
        if ctrl && shift && !alt {
            match (ch, &event.logical_key) {
                (Some('t'), _) => return self.new_tab(None),
                (Some('k'), _) => return self.new_tab(Some("claude")),
                (Some('x'), _) => return self.new_tab(Some("codex")),
                (Some('w'), _) => return self.close_tab(self.active),
                (Some('c'), _) => return self.copy_selection(),
                (Some('v'), _) => {
                    self.paste();
                    return;
                }
                (_, Key::Named(NamedKey::Tab)) => return self.switch_tab(-1),
                _ => {}
            }
        }
        if ctrl && !shift && !alt {
            match (ch, &event.logical_key) {
                // Si no hay nada que pegar, Ctrl+V llega al programa.
                (Some('v'), _) if self.paste() => return,
                (_, Key::Named(NamedKey::Tab)) => return self.switch_tab(1),
                (Some('+') | Some('='), _) => return self.set_font_px(self.font_px + 1.0),
                (Some('-'), _) => return self.set_font_px(self.font_px - 1.0),
                (Some('0'), _) => return self.set_font_px(FONT_PX),
                _ => {}
            }
        }
        if shift && !ctrl && !alt {
            let scroll = match &event.logical_key {
                Key::Named(NamedKey::PageUp) => Some(Scroll::PageUp),
                Key::Named(NamedKey::PageDown) => Some(Scroll::PageDown),
                Key::Named(NamedKey::Home) => Some(Scroll::Top),
                Key::Named(NamedKey::End) => Some(Scroll::Bottom),
                Key::Named(NamedKey::Insert) => {
                    self.paste();
                    return;
                }
                _ => None,
            };
            if let Some(scroll) = scroll {
                if let Some(s) = self.sessions.get(self.active) {
                    let mut term = s.term.lock();
                    if !term.mode().contains(TermMode::ALT_SCREEN) {
                        term.scroll_display(scroll);
                        drop(term);
                        return self.request_redraw();
                    }
                }
            }
        }

        // Todo lo demás va al programa que corre en la terminal.
        let Some(s) = self.sessions.get(self.active) else { return };
        let id = s.id;
        let app_cursor = s.term.lock().mode().contains(TermMode::APP_CURSOR);
        if let Some(bytes) = input::key_to_bytes(&event, self.mods, app_cursor) {
            {
                let mut term = s.term.lock();
                term.scroll_display(Scroll::Bottom);
                term.selection = None;
            }
            s.write(bytes);
            self.clear_saved_selection(id);
        }
    }

    // ---------- Ratón ----------

    /// Envía un evento de ratón al programa si lo pidió (modo ratón). Devuelve `true` si se envió.
    fn mouse_report(&self, button: u8, pressed: bool, motion: bool) -> bool {
        let Some(s) = self.sessions.get(self.active) else { return false };
        let mode = *s.term.lock().mode();
        if !mode.intersects(TermMode::MOUSE_MODE) || self.mods.shift_key() {
            return false;
        }
        if motion && !mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) {
            return true;
        }
        let (col, row, _) = self.cell_at(self.mouse.0, self.mouse.1);
        let mut b = button;
        if self.mods.alt_key() {
            b += 8;
        }
        if self.mods.control_key() {
            b += 16;
        }
        if motion {
            b += 32;
        }
        let bytes = if mode.contains(TermMode::SGR_MOUSE) {
            format!("\x1b[<{b};{};{}{}", col + 1, row + 1, if pressed { 'M' } else { 'm' }).into_bytes()
        } else {
            let b = if pressed || button >= 64 { b } else { 3 };
            let enc = |v: usize| (32 + v + 1).min(255) as u8;
            vec![0x1b, b'[', b'M', 32 + b, enc(col), enc(row)]
        };
        s.write(bytes);
        true
    }

    fn selection_point(&self) -> (Point, Side) {
        let (col, row, side) = self.cell_at(self.mouse.0, self.mouse.1);
        let offset = self.sessions[self.active].term.lock().grid().display_offset() as i32;
        (Point::new(Line(row as i32 - offset), Column(col)), side)
    }

    fn link_under_mouse(&self) -> Option<Link> {
        // Mientras se arrastra (texto o una pestaña) no se resaltan enlaces.
        if !self.mouse_inside || self.left_down || self.drag_tab.is_some() {
            return None;
        }
        let s = self.sessions.get(self.active)?;
        let (x, y) = self.mouse;
        let (pad, top) = (self.padding(), self.tab_bar().height + self.padding());
        let size = self.grid_size();
        let right = (pad + size.cols * self.fonts.cell_w) as f64;
        let bottom = (top + size.rows * self.fonts.cell_h) as f64;
        // `cell_at` ajusta a la celda más cercana; aquí los márgenes no cuentan.
        if x < pad as f64 || x >= right || y < top as f64 || y >= bottom {
            return None;
        }
        let (col, row, _) = self.cell_at(x, y);
        let term = s.term.lock();
        // La ventana puede haber cambiado de tamaño antes que la terminal.
        if col >= term.columns() || row >= term.screen_lines() {
            return None;
        }
        let offset = term.grid().display_offset() as i32;
        links::link_at(&term, Point::new(Line(row as i32 - offset), Column(col)))
    }

    /// Actualiza el enlace resaltado y el cursor. Devuelve `true` si cambió el enlace.
    fn refresh_link(&mut self) -> bool {
        let link = self.link_under_mouse();
        let changed = link != self.hover_link;
        self.hover_link = link;
        if let Some(g) = &self.gfx {
            // La mano avisa que el clic va a abrir el enlace.
            let hand = self.hover_link.is_some() && self.mods.control_key();
            // La mano cerrada avisa que al soltar la pestaña se abre una ventana nueva.
            let icon = if self.drag_tab.is_some() && self.drop_detaches() {
                CursorIcon::Grabbing
            } else if hand {
                CursorIcon::Pointer
            } else {
                CursorIcon::Default
            };
            g.window.set_cursor(icon);
        }
        changed
    }

    fn on_mouse_button(&mut self, state: ElementState, button: MouseButton) {
        let pressed = state == ElementState::Pressed;
        if self.sessions.is_empty() {
            return;
        }

        // Al soltar una pestaña arrastrada, el clic no llega a la terminal.
        if !pressed && button == MouseButton::Left {
            if let Some(i) = self.drag_tab.take() {
                if self.drop_detaches() {
                    self.detach = Some(i);
                }
                self.refresh_link();
                return;
            }
        }

        // Clic en la barra de pestañas.
        if pressed && self.mouse.1 < self.tab_bar().height as f64 {
            match (self.hit_test(self.mouse.0, self.mouse.1), button) {
                (Hit::Tab(i), MouseButton::Middle) | (Hit::Close(i), MouseButton::Left) => self.close_tab(i),
                (Hit::Tab(i), MouseButton::Left) => {
                    self.active = i;
                    self.drag_tab = Some(i);
                    self.update_title();
                    self.request_redraw();
                }
                (Hit::Plus, MouseButton::Left) => self.new_tab(None),
                (Hit::Claude, MouseButton::Left) => self.new_tab(Some("claude")),
                (Hit::Codex, MouseButton::Left) => self.new_tab(Some("codex")),
                (Hit::Update, MouseButton::Left) => self.start_update(),
                _ => {}
            }
            return;
        }

        let code = match button {
            MouseButton::Left => 0,
            MouseButton::Middle => 1,
            MouseButton::Right => 2,
            _ => return,
        };
        // El botón izquierdo siempre selecciona texto (no se envía al programa aunque
        // tenga el modo ratón activo), así no hace falta mantener Mayús.
        if button != MouseButton::Left && self.mouse_report(code, pressed, false) {
            return;
        }

        // Ctrl + clic abre el enlace en el navegador.
        if pressed && button == MouseButton::Left && self.mods.control_key() {
            if let Some(link) = self.link_under_mouse() {
                links::open(&link.url);
                return;
            }
        }

        match (button, pressed) {
            (MouseButton::Left, true) => {
                self.left_down = true;
                // Detecta doble y triple clic.
                let clicks = match self.last_click {
                    Some((t, n)) if t.elapsed() < Duration::from_millis(400) => n % 3 + 1,
                    _ => 1,
                };
                self.last_click = Some((Instant::now(), clicks));
                let ty = match clicks {
                    2 => SelectionType::Semantic,
                    3 => SelectionType::Lines,
                    _ => SelectionType::Simple,
                };
                let (point, side) = self.selection_point();
                let mut term = self.sessions[self.active].term.lock();
                // Mayús + clic extiende la selección que ya existe (sirve para
                // seleccionar texto que no entra en pantalla).
                match term.selection.as_mut() {
                    Some(sel) if self.mods.shift_key() && clicks == 1 => sel.update(point, side),
                    _ => term.selection = Some(Selection::new(ty, point, side)),
                }
                let id = self.sessions[self.active].id;
                drop(term);
                self.clear_saved_selection(id);
                self.request_redraw();
            }
            // Al soltar: si quedó texto seleccionado, se copia automáticamente.
            (MouseButton::Left, false) => {
                // Si el clic no empezó una selección (abrió un enlace), no hay nada que copiar.
                self.autoscroll = None;
                if !std::mem::take(&mut self.left_down) {
                    return;
                }
                let has_sel = {
                    let term = self.sessions[self.active].term.lock();
                    term.selection.as_ref().is_some_and(|s| !s.is_empty())
                };
                if has_sel {
                    self.copy_selection();
                }
            }
            // Clic derecho: copia si hay selección, si no pega (como en Windows Terminal).
            (MouseButton::Right, true) => {
                let has_sel = {
                    let term = self.sessions[self.active].term.lock();
                    term.selection.as_ref().is_some_and(|s| !s.is_empty())
                };
                if has_sel {
                    self.copy_selection();
                    self.sessions[self.active].term.lock().selection = None;
                    let id = self.sessions[self.active].id;
                    self.clear_saved_selection(id);
                    self.request_redraw();
                } else {
                    self.paste();
                }
            }
            (MouseButton::Middle, true) => {
                self.paste();
            }
            _ => {}
        }
    }

    fn on_mouse_move(&mut self, x: f64, y: f64) {
        self.mouse = (x, y);
        self.mouse_inside = true;
        if self.refresh_link() {
            self.request_redraw();
        }
        let hit = self.hit_test(x, y);
        if hit != self.hover {
            self.hover = hit;
            self.request_redraw();
        }
        // Arrastre de una pestaña: ocupa el lugar que está bajo el ratón.
        if let Some(from) = self.drag_tab {
            if self.drop_detaches() {
                return;
            }
            let to = self.tab_slot_at(x);
            if from != to {
                self.move_tab(from, to);
                self.drag_tab = Some(to);
            }
            return;
        }
        // Al arrastrar una selección el ratón puede pasar sobre la barra de pestañas.
        if self.sessions.is_empty() || (y < self.tab_bar().height as f64 && !self.left_down) {
            return;
        }
        if self.left_down {
            self.extend_selection();
            // Fuera de la terminal (arriba o abajo) se desplaza sola.
            if self.autoscroll_lines() != 0 {
                self.autoscroll.get_or_insert_with(Instant::now);
            } else {
                self.autoscroll = None;
            }
        }
    }

    /// Lleva el extremo de la selección hasta la celda bajo el ratón.
    fn extend_selection(&mut self) {
        let (point, side) = self.selection_point();
        if let Some(sel) = self.sessions[self.active].term.lock().selection.as_mut() {
            sel.update(point, side);
        }
        self.request_redraw();
    }

    /// Líneas a desplazar por paso al arrastrar fuera de la terminal:
    /// positivo hacia arriba, negativo hacia abajo; más rápido cuanto más lejos.
    fn autoscroll_lines(&self) -> i32 {
        let y = self.mouse.1;
        let top = (self.tab_bar().height + self.padding()) as f64;
        let bottom = top + (self.grid_size().rows * self.fonts.cell_h) as f64;
        let ch = self.fonts.cell_h as f64;
        if y < top {
            1 + ((top - y) / ch) as i32
        } else if y >= bottom {
            -(1 + ((y - bottom) / ch) as i32)
        } else {
            0
        }
    }

    /// Paso del desplazamiento automático. Devuelve cuándo toca el siguiente.
    fn tick_autoscroll(&mut self) -> Option<Instant> {
        let due = self.autoscroll?;
        if !self.left_down || self.sessions.is_empty() {
            self.autoscroll = None;
            return None;
        }
        if Instant::now() >= due {
            let lines = self.autoscroll_lines();
            if lines == 0 {
                self.autoscroll = None;
                return None;
            }
            self.sessions[self.active].term.lock().scroll_display(Scroll::Delta(lines.clamp(-10, 10)));
            self.extend_selection();
            self.autoscroll = Some(Instant::now() + Duration::from_millis(50));
        }
        self.autoscroll
    }

    fn on_wheel(&mut self, delta: MouseScrollDelta) {
        let lines = match delta {
            MouseScrollDelta::LineDelta(_, y) => y as f64 * 3.0,
            MouseScrollDelta::PixelDelta(p) => p.y / self.fonts.cell_h as f64,
        };
        self.scroll_acc += lines;
        let steps = self.scroll_acc.trunc() as i32;
        if steps == 0 {
            return;
        }
        self.scroll_acc -= steps as f64;

        let Some(s) = self.sessions.get(self.active) else { return };
        let (mode, has_sel) = {
            let term = s.term.lock();
            (*term.mode(), term.selection.as_ref().is_some_and(|s| !s.is_empty()))
        };
        let button = if steps > 0 { 64 } else { 65 };
        // Mientras se selecciona (o hay algo seleccionado) la rueda mueve el historial
        // de la terminal: si se la pasara al programa, éste redibujaría la pantalla y
        // la selección se perdería.
        let selecting = (self.left_down || has_sel) && !mode.contains(TermMode::ALT_SCREEN);
        if selecting {
            s.term.lock().scroll_display(Scroll::Delta(steps));
            self.request_redraw();
        } else if mode.intersects(TermMode::MOUSE_MODE) && !self.mods.shift_key() {
            for _ in 0..steps.abs() {
                self.mouse_report(button, true, false);
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            // Programas a pantalla completa sin ratón: se simulan flechas.
            let arrow: &[u8] = match (steps > 0, mode.contains(TermMode::APP_CURSOR)) {
                (true, true) => b"\x1bOA",
                (true, false) => b"\x1b[A",
                (false, true) => b"\x1bOB",
                (false, false) => b"\x1b[B",
            };
            s.write(arrow.repeat(steps.unsigned_abs() as usize));
        } else {
            s.term.lock().scroll_display(Scroll::Delta(steps));
            self.request_redraw();
        }
    }

    // ---------- Dibujo ----------

    fn redraw(&mut self) {
        // El texto bajo el ratón puede haber cambiado sin que el ratón se mueva.
        self.refresh_link();
        let bar = self.tab_bar();
        let pad = self.padding();
        let titles: Vec<&str> = self.sessions.iter().map(|s| s.title.as_str()).collect();
        let update_label = self.update.label();
        let session_id = self.sessions.get(self.active).map(|session| session.id);
        if self.search.as_ref().is_some_and(|search| Some(search.session_id) != session_id) { self.search = None; }
        let Some(gfx) = self.gfx.as_mut() else { return };
        let size = gfx.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
        if gfx.surface.resize(w, h).is_err() {
            return;
        }
        let Ok(mut buffer) = gfx.surface.buffer_mut() else { return };
        let mut frame = Frame { buf: &mut buffer, w: w.get() as usize, h: h.get() as usize };

        if let Some(s) = self.sessions.get(self.active) {
            let term = s.term.lock();
            frame.clear(self.palette.index(NamedColor::Background as usize, term.colors()));
            render::draw_terminal(&mut frame, &mut self.fonts, &self.palette, &term, pad, bar.height + pad, self.focused, self.hover_link.as_ref(), self.search.as_ref().and_then(|search| search.current.as_ref()));
        } else {
            frame.clear(colors::DEFAULT_BG);
        }
        let hover_x = (self.hover != Hit::Nothing).then_some(self.mouse.0 as usize);
        bar.draw(&mut frame, &mut self.fonts, &titles, self.active, hover_x, update_label.as_deref());

        if let Some(search) = &self.search {
            let arriba = !search.current.as_ref().is_some_and(|found| self.sessions.get(self.active).is_some_and(|session| {
                let fila = found.start().line.0 + session.term.lock().grid().display_offset() as i32;
                fila == 0
            }));
            render::draw_search(&mut frame, &mut self.fonts, search, bar.height, arriba);
        }
        let _ = buffer.present();
    }
}

impl Win {
    /// Crea la ventana en pantalla, del tamaño y en el lugar pedidos (si se indican).
    fn open(
        &mut self,
        el: &ActiveEventLoop,
        size: Option<PhysicalSize<u32>>,
        pos: Option<PhysicalPosition<i32>>,
    ) -> Result<(), String> {
        #[allow(unused_mut)]
        let mut attrs = Window::default_attributes()
            .with_title(APP_NAME)
            .with_window_icon(window_icon())
            .with_inner_size(LogicalSize::new(960.0, 600.0))
            .with_min_inner_size(LogicalSize::new(320.0, 200.0));
        // Mismo id que el .desktop, para que el escritorio asocie la ventana con el lanzador
        #[cfg(target_os = "linux")]
        {
            use winit::platform::wayland::WindowAttributesExtWayland;
            use winit::platform::x11::WindowAttributesExtX11;
            attrs = WindowAttributesExtWayland::with_name(attrs, "novaterm", "novaterm");
            attrs = WindowAttributesExtX11::with_name(attrs, "novaterm", "novaterm");
        }
        if let Some(size) = size {
            attrs = attrs.with_inner_size(size);
        }
        if let Some(pos) = pos {
            attrs = attrs.with_position(pos);
        }
        let window = Arc::new(el.create_window(attrs).map_err(|e| e.to_string())?);
        let context = softbuffer::Context::new(window.clone()).map_err(|e| e.to_string())?;
        let surface = softbuffer::Surface::new(&context, window.clone()).map_err(|e| e.to_string())?;

        self.scale = window.scale_factor();
        self.fonts.set_size(self.font_px * self.scale as f32);
        self.gfx = Some(Gfx { window, surface, _context: context });
        Ok(())
    }

    fn window_id(&self) -> Option<WindowId> {
        self.gfx.as_ref().map(|g| g.window.id())
    }

    fn on_window_event(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.closed = true,
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::Resized(_) => self.resize_all(),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale = scale_factor;
                self.set_font_px(self.font_px);
            }
            WindowEvent::ModifiersChanged(m) => {
                self.mods = m.state();
                self.refresh_link();
            }
            WindowEvent::KeyboardInput { event, .. } => self.on_key(event),
            WindowEvent::CursorMoved { position, .. } => self.on_mouse_move(position.x, position.y),
            WindowEvent::CursorLeft { .. } => {
                self.mouse_inside = false;
                if self.refresh_link() {
                    self.request_redraw();
                }
                if self.hover != Hit::Nothing {
                    self.hover = Hit::Nothing;
                    self.request_redraw();
                }
            }
            WindowEvent::MouseInput { state, button, .. } => self.on_mouse_button(state, button),
            WindowEvent::MouseWheel { delta, .. } => self.on_wheel(delta),
            WindowEvent::Focused(focused) => {
                if focused {
                    self.restore_selection_on_focus_gain();
                } else {
                    self.save_selection_on_focus_loss();
                }
                self.focused = focused;
                if !focused {
                    // Si la ventana pierde el foco, puede no llegar el aviso de soltar.
                    self.drag_tab = None;
                    self.left_down = false;
                    self.autoscroll = None;
                }
                if let Some(s) = self.sessions.get(self.active) {
                    let report = {
                        let mut term = s.term.lock();
                        term.is_focused = focused;
                        term.mode().contains(TermMode::FOCUS_IN_OUT)
                    };
                    if report {
                        s.write(if focused { b"\x1b[I".to_vec() } else { b"\x1b[O".to_vec() });
                    }
                }
                self.request_redraw();
            }
            // Arrastrar un archivo a la ventana escribe su ruta (útil para pasar imágenes a Claude).
            WindowEvent::DroppedFile(path) => {
                self.paste_text(&paste::quote_path(&path));
            }
            _ => {}
        }
    }
}

/// El programa: todas las ventanas abiertas, en un solo proceso.
struct App {
    proxy: EventLoopProxy<UserEvent>,
    windows: Vec<Win>,
}

impl App {
    /// Pasa una pestaña de la ventana `w` a una ventana nueva; la shell sigue corriendo.
    fn detach_tab(&mut self, w: usize, tab: usize, el: &ActiveEventLoop) {
        let src = &self.windows[w];
        let Some(g) = src.gfx.as_ref().filter(|_| tab < src.sessions.len()) else { return };
        // Maximizada se usa el tamaño normal, para que la ventana nueva no tape todo.
        let big = g.window.is_maximized() || g.window.fullscreen().is_some();
        let size = (!big).then(|| g.window.inner_size());
        // La ventana nueva aparece donde se soltó (en Wayland el lugar lo elige el escritorio).
        let pos = g.window.inner_position().ok().map(|p| {
            PhysicalPosition::new(p.x + src.mouse.0 as i32 - 60, p.y + src.mouse.1 as i32 - 15)
        });

        let mut win = Win::new(self.proxy.clone());
        win.font_px = src.font_px;
        win.update = src.update.clone();
        // La ventana se crea antes de sacar la pestaña: si falla, no se pierde nada.
        if let Err(e) = win.open(el, size, pos) {
            eprintln!("No se pudo abrir otra ventana: {e}");
            return;
        }
        win.sessions.push(self.windows[w].take_tab(tab));
        win.resize_all();
        win.update_title();
        self.windows.push(win);
    }

    fn on_update(&mut self, msg: update::Msg, el: &ActiveEventLoop) {
        let status = match msg {
            update::Msg::Available(tag) => update::Status::Available(tag),
            update::Msg::Failed(tag, err) => {
                eprintln!("No se pudo actualizar: {err}");
                update::Status::Failed(tag)
            }
            // La versión nueva ya se está abriendo.
            update::Msg::Restart => return el.exit(),
        };
        self.set_update(status);
    }

    /// Todas las ventanas muestran el mismo estado de actualización.
    fn set_update(&mut self, status: update::Status) {
        for win in &mut self.windows {
            if win.update != status {
                win.update = status.clone();
                win.request_redraw();
            }
        }
    }

    /// Cierra las ventanas sin pestañas; con la última termina el programa.
    fn close_finished(&mut self, el: &ActiveEventLoop) {
        self.windows.retain(|w| !w.closed);
        if self.windows.is_empty() {
            el.exit();
        }
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if !self.windows.is_empty() {
            return;
        }
        let mut win = Win::new(self.proxy.clone());
        win.open(el, None, None).expect("no se pudo crear la ventana");
        win.new_tab(None);
        self.windows.push(win);
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: UserEvent) {
        match event {
            // La pestaña puede haber cambiado de ventana.
            UserEvent::Term(id, ev) => {
                if let Some(win) = self.windows.iter_mut().find(|w| w.sessions.iter().any(|s| s.id == id)) {
                    win.on_term_event(id, ev);
                }
            }
            UserEvent::Update(msg) => self.on_update(msg, el),
        }
        self.close_finished(el);
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let next = self.windows.iter_mut().filter_map(|w| w.tick_autoscroll()).min();
        el.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(w) = self.windows.iter().position(|w| w.window_id() == Some(id)) else { return };
        self.windows[w].on_window_event(event);
        if let Some(tab) = self.windows[w].detach.take() {
            self.detach_tab(w, tab, el);
        }
        let status = self.windows[w].update.clone();
        self.set_update(status);
        self.close_finished(el);
    }
}

fn main() {
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .expect("no se pudo crear el bucle de eventos");
    update::cleanup();
    paste::cleanup();
    update::start_checker(event_loop.create_proxy());
    let mut app = App { proxy: event_loop.create_proxy(), windows: Vec::new() };
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("Error: {e}");
    }
}
