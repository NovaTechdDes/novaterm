//! Dibujo por CPU en un búfer de píxeles 0x00RRGGBB.

use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::CursorShape;

use crate::blocks;
use crate::colors::{self, Palette};
use crate::font::Fonts;
use crate::links::Link;

pub struct Frame<'a> {
    pub buf: &'a mut [u32],
    pub w: usize,
    pub h: usize,
}

impl Frame<'_> {
    pub fn clear(&mut self, color: u32) {
        self.buf.fill(color);
    }

    pub fn fill_rect(&mut self, x: usize, y: usize, w: usize, h: usize, color: u32) {
        let x1 = (x + w).min(self.w);
        let y1 = (y + h).min(self.h);
        if x >= x1 || y >= y1 {
            return;
        }
        for row in y..y1 {
            self.buf[row * self.w + x..row * self.w + x1].fill(color);
        }
    }

    /// Dibuja un carácter dentro de la celda cuya esquina superior izquierda es (x, y).
    pub fn draw_char(&mut self, fonts: &mut Fonts, c: char, bold: bool, x: usize, y: usize, fg: u32) {
        let g = fonts.glyph(c, bold);
        if g.width == 0 || g.height == 0 {
            return;
        }
        let gx = x as i32 + g.left;
        let gy = y as i32 + g.top;
        for row in 0..g.height {
            let py = gy + row as i32;
            if py < 0 || py >= self.h as i32 {
                continue;
            }
            let line = py as usize * self.w;
            for col in 0..g.width {
                let a = g.bitmap[row * g.width + col];
                if a == 0 {
                    continue;
                }
                let px = gx + col as i32;
                if px < 0 || px >= self.w as i32 {
                    continue;
                }
                let i = line + px as usize;
                self.buf[i] = colors::blend(self.buf[i], fg, a);
            }
        }
    }

    /// Dibuja texto en una línea; devuelve el ancho usado. Corta con "…" si no cabe.
    pub fn draw_text(&mut self, fonts: &mut Fonts, text: &str, x: usize, y: usize, fg: u32, max_w: usize) -> usize {
        let cw = fonts.cell_w;
        let max_chars = max_w / cw;
        let count = text.chars().count();
        let mut cx = x;
        for (i, c) in text.chars().enumerate() {
            if i >= max_chars {
                break;
            }
            let c = if count > max_chars && i + 1 == max_chars { '…' } else { c };
            self.draw_char(fonts, c, false, cx, y, fg);
            cx += cw;
        }
        cx - x
    }
}

/// Dibuja el contenido visible de la terminal a partir de (x0, y0).
pub fn draw_terminal<L: alacritty_terminal::event::EventListener>(
    frame: &mut Frame,
    fonts: &mut Fonts,
    palette: &Palette,
    term: &Term<L>,
    x0: usize,
    y0: usize,
    focused: bool,
    hover_link: Option<&Link>,
    found: Option<&alacritty_terminal::term::search::Match>,
) {
    let (cw, ch) = (fonts.cell_w, fonts.cell_h);
    let content = term.renderable_content();
    let offset = content.display_offset as i32;
    let selection = content.selection;
    let term_colors = content.colors;
    let cursor = content.cursor;
    let cursor_visible = content.mode.contains(TermMode::SHOW_CURSOR) && cursor.shape != CursorShape::Hidden;
    let cursor_color = palette.index(alacritty_terminal::vte::ansi::NamedColor::Cursor as usize, term_colors);
    let default_bg = palette.index(alacritty_terminal::vte::ansi::NamedColor::Background as usize, term_colors);
    let line_h = (ch / 14).max(1);

    let mut cursor_rect = None;

    for indexed in content.display_iter {
        let point = indexed.point;
        let cell = indexed.cell;
        let row = point.line.0 + offset;
        if row < 0 || cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        let x = x0 + point.column.0 * cw;
        let y = y0 + row as usize * ch;
        let width = if cell.flags.contains(Flags::WIDE_CHAR) { 2 * cw } else { cw };

        let mut fg = palette.resolve(cell.fg, term_colors);
        let mut bg = palette.resolve(cell.bg, term_colors);
        if cell.flags.contains(Flags::DIM) {
            fg = colors::dim(fg);
        }
        if cell.flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        if cell.flags.contains(Flags::HIDDEN) {
            fg = bg;
        }
        let is_link = hover_link.is_some_and(|l| l.cells.contains(&point));
        if is_link {
            fg = colors::LINK_FG;
            bg = colors::LINK_BG;
        }
        if selection.is_some_and(|s| s.contains(point)) {
            bg = colors::SELECTION_BG;
        }

        let coincide = !cell.flags.contains(Flags::HIDDEN) && found.is_some_and(|rango| rango.contains(&point));
        if coincide {
            fg = 0x201600;
            bg = 0xffcf67;
        }
        let is_cursor = cursor_visible && cursor.point == point && !coincide;
        if is_cursor {
            if focused && cursor.shape == CursorShape::Block {
                bg = cursor_color;
                fg = default_bg;
            } else {
                cursor_rect = Some((x, y, width, cursor.shape));
            }
        }

        if bg != default_bg {
            frame.fill_rect(x, y, width, ch, bg);
        }
        if cell.c != ' ' && cell.c != '\t' && !blocks::draw(frame, cell.c, x, y, width, ch, fg, bg) {
            frame.draw_char(fonts, cell.c, cell.flags.contains(Flags::BOLD), x, y, fg);
        }
        if is_link || cell.flags.intersects(Flags::ALL_UNDERLINES) {
            frame.fill_rect(x, y + fonts.baseline + line_h, width, line_h, fg);
        }
        if cell.flags.contains(Flags::STRIKEOUT) {
            frame.fill_rect(x, y + ch / 2, width, line_h, fg);
        }
    }

    // Formas de cursor que no son bloque sólido (o ventana sin foco).
    if let Some((x, y, w, shape)) = cursor_rect {
        let t = (cw / 8).max(2);
        match shape {
            CursorShape::Beam => frame.fill_rect(x, y, t, ch, cursor_color),
            CursorShape::Underline => frame.fill_rect(x, y + ch - t, w, t, cursor_color),
            _ => {
                frame.fill_rect(x, y, w, 1, cursor_color);
                frame.fill_rect(x, y + ch - 1, w, 1, cursor_color);
                frame.fill_rect(x, y, 1, ch, cursor_color);
                frame.fill_rect(x + w - 1, y, 1, ch, cursor_color);
            }
        }
    }
}

pub fn draw_search(frame: &mut Frame, fonts: &mut Fonts, search: &crate::search::Search, top: usize, arriba: bool) {
    let alto = fonts.cell_h + 12;
    let y = if arriba { top } else { frame.h.saturating_sub(alto).max(top) };
    let espacio = 8;
    frame.fill_rect(0, y, frame.w, alto, 0x262c35);
    let disponible = frame.w.saturating_sub(2 * espacio);
    let atajos = if search.checked && search.current.is_none() { "Sin coincidencias · Esc cierra" }
        else { "Enter siguiente · Mayús+Enter anterior · Esc cierra" };
    let ancho_atajos = atajos.chars().count() * fonts.cell_w;
    let mostrar_atajos = disponible > ancho_atajos + 18 * fonts.cell_w;
    let ancho_consulta = if mostrar_atajos { disponible - ancho_atajos - espacio } else { disponible };
    let caracteres = ancho_consulta / fonts.cell_w;
    let extremo: String = search.query.chars().skip(search.query.chars().count().saturating_sub(caracteres.saturating_sub(9))).collect();
    frame.draw_text(fonts, &format!("Buscar: {extremo}▏"), espacio, y + 6, 0xf5f6f8, ancho_consulta);
    if mostrar_atajos {
        frame.draw_text(fonts, atajos, frame.w - espacio - ancho_atajos, y + 6, 0xd2d7df, ancho_atajos);
    }
}

/// Posiciones de los elementos de la barra de pestañas (para dibujar y para clics).
pub struct TabBar {
    pub height: usize,
    pub pad: usize,
    /// (x, ancho) de cada pestaña.
    pub tabs: Vec<(usize, usize)>,
    pub close_w: usize,
    pub plus: (usize, usize),
    pub claude: (usize, usize),
    pub codex: (usize, usize),
    /// Botón "Actualizar" (solo si hay una versión nueva).
    pub update: Option<(usize, usize)>,
}

pub const CLAUDE_LABEL: &str = "✻ claude";
pub const CODEX_LABEL: &str = "✦ codex";

impl TabBar {
    pub fn layout(n: usize, width: usize, fonts: &Fonts, update_label: Option<&str>) -> Self {
        let pad = (fonts.cell_h / 3).max(3);
        let height = fonts.cell_h + 2 * pad;
        let claude_w = CLAUDE_LABEL.chars().count() * fonts.cell_w + 2 * pad;
        let codex_w = CODEX_LABEL.chars().count() * fonts.cell_w + 2 * pad;
        let update_w = update_label.map_or(0, |l| l.chars().count() * fonts.cell_w + 2 * pad);
        let plus_w = fonts.cell_w + 2 * pad;
        let available = width.saturating_sub(claude_w + codex_w + update_w + plus_w + 3 * pad);
        let max_tab = fonts.cell_w * 24;
        let tab_w = if n == 0 { 0 } else { (available / n).min(max_tab) };

        let tabs = (0..n).map(|i| (i * tab_w, tab_w)).collect();
        let plus = (n * tab_w, plus_w);
        let codex = (width.saturating_sub(codex_w + pad / 2), codex_w);
        let claude = (codex.0.saturating_sub(claude_w + pad / 2), claude_w);
        let update = update_label.map(|_| (claude.0.saturating_sub(update_w + pad / 2), update_w));
        TabBar { height, pad, tabs, close_w: fonts.cell_w + pad, plus, claude, codex, update }
    }

    pub fn draw(
        &self,
        frame: &mut Frame,
        fonts: &mut Fonts,
        titles: &[&str],
        active: usize,
        hover_x: Option<usize>,
        update_label: Option<&str>,
    ) {
        let (pad, h) = (self.pad, self.height);
        frame.fill_rect(0, 0, frame.w, h, colors::UI_BG);

        for (i, &(x, w)) in self.tabs.iter().enumerate() {
            let hovered = hover_x.is_some_and(|hx| hx >= x && hx < x + w);
            if i == active {
                frame.fill_rect(x, 0, w, h, colors::UI_TAB_ACTIVE);
                frame.fill_rect(x, 0, w, 2, colors::UI_ACCENT);
            } else if hovered {
                frame.fill_rect(x, 0, w, h, colors::UI_TAB_HOVER);
            }
            let fg = if i == active { colors::UI_TEXT } else { colors::UI_TEXT_DIM };
            let text_w = w.saturating_sub(2 * pad + self.close_w);
            frame.draw_text(fonts, titles[i], x + pad, pad, fg, text_w);
            frame.draw_char(fonts, '×', false, x + w - self.close_w, pad, colors::UI_TEXT_DIM);
            // Separador entre pestañas.
            frame.fill_rect(x + w - 1, pad, 1, h - 2 * pad, colors::UI_TAB_HOVER);
        }

        let (px, _) = self.plus;
        frame.draw_char(fonts, '+', true, px + pad, pad, colors::UI_TEXT);

        let (cx, cw) = self.claude;
        if hover_x.is_some_and(|hx| hx >= cx && hx < cx + cw) {
            frame.fill_rect(cx, 0, cw, h, colors::UI_TAB_HOVER);
        }
        frame.draw_text(fonts, CLAUDE_LABEL, cx + pad, pad, colors::UI_ACCENT, cw);

        let (dx, dw) = self.codex;
        if hover_x.is_some_and(|hx| hx >= dx && hx < dx + dw) {
            frame.fill_rect(dx, 0, dw, h, colors::UI_TAB_HOVER);
        }
        frame.draw_text(fonts, CODEX_LABEL, dx + pad, pad, colors::UI_ACCENT, dw);

        if let (Some((ux, uw)), Some(label)) = (self.update, update_label) {
            let hovered = hover_x.is_some_and(|hx| hx >= ux && hx < ux + uw);
            let bg = if hovered { colors::UI_ACCENT_HOVER } else { colors::UI_ACCENT };
            frame.fill_rect(ux, pad / 2, uw, h - pad, bg);
            frame.draw_text(fonts, label, ux + pad, pad, colors::UI_BG, uw);
        }
    }
}
