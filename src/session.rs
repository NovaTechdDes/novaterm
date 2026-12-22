//! Una sesión = una pestaña: un proceso de shell en un PTY + su estado de terminal.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use alacritty_terminal::event::{Event, EventListener, Notify, OnResize, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, Msg, Notifier};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{self, Term};
use alacritty_terminal::tty;
use winit::event_loop::EventLoopProxy;

/// Eventos que llegan desde los hilos de las terminales al hilo de la ventana.
pub enum UserEvent {
    Term(u64, Event),
    /// Novedades del buscador de actualizaciones.
    Update(crate::update::Msg),
}

/// Reenvía los eventos de la terminal al bucle de eventos de la ventana.
#[derive(Clone)]
pub struct Listener {
    id: u64,
    proxy: EventLoopProxy<UserEvent>,
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let _ = self.proxy.send_event(UserEvent::Term(self.id, event));
    }
}

/// Tamaño de la terminal en celdas.
#[derive(Clone, Copy)]
pub struct TermSize {
    pub cols: usize,
    pub rows: usize,
}

impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

pub struct Session {
    pub id: u64,
    pub title: String,
    pub term: Arc<FairMutex<Term<Listener>>>,
    notifier: Notifier,
    /// Proceso de la shell.
    pid: Option<u32>,
}

impl Session {
    /// `dir` es la carpeta donde se abre; si es `None` se usa la inicial.
    pub fn spawn(
        id: u64,
        proxy: EventLoopProxy<UserEvent>,
        size: TermSize,
        cell_w: usize,
        cell_h: usize,
        dir: Option<PathBuf>,
    ) -> std::io::Result<Self> {
        let listener = Listener { id, proxy };

        let config = term::Config { scrolling_history: 5000, ..Default::default() };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, listener.clone())));

        let mut env = HashMap::new();
        env.insert("TERM".to_string(), "xterm-256color".to_string());
        env.insert("COLORTERM".to_string(), "truecolor".to_string());
        env.insert("TERM_PROGRAM".to_string(), "novaterm".to_string());

        let options = tty::Options {
            shell: shell(),
            working_directory: dir.or_else(start_dir),
            drain_on_exit: false,
            env,
            ..Default::default()
        };

        let pty = tty::new(&options, window_size(size, cell_w, cell_h), id)?;
        #[cfg(windows)]
        let pid = pty.child_watcher().pid().map(|p| p.get());
        #[cfg(not(windows))]
        let pid = Some(pty.child().id());
        let event_loop = EventLoop::new(term.clone(), listener, pty, false, false)?;
        let notifier = Notifier(event_loop.channel());
        event_loop.spawn();

        Ok(Session { id, title: "terminal".into(), term, notifier, pid })
    }

    /// Carpeta en la que está la shell ahora mismo.
    pub fn cwd(&self) -> Option<PathBuf> {
        self.pid.and_then(crate::cwd::of_process)
    }

    /// Envía bytes al proceso (teclado, pegar, respuestas a la terminal...).
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        self.notifier.notify(bytes);
    }

    pub fn resize(&mut self, size: TermSize, cell_w: usize, cell_h: usize) {
        self.notifier.on_resize(window_size(size, cell_w, cell_h));
        self.term.lock().resize(size);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.notifier.0.send(Msg::Shutdown);
    }
}

pub fn window_size(size: TermSize, cell_w: usize, cell_h: usize) -> WindowSize {
    WindowSize {
        num_lines: size.rows as u16,
        num_cols: size.cols as u16,
        cell_width: cell_w as u16,
        cell_height: cell_h as u16,
    }
}

/// PowerShell en Windows, avisando de su carpeta (ver `cwd.rs`).
#[cfg(windows)]
fn shell() -> Option<tty::Shell> {
    let init = format!("\"{}\"", crate::cwd::POWERSHELL_INIT);
    Some(tty::Shell::new("powershell".into(), vec!["-NoExit".into(), "-Command".into(), init]))
}

/// En Linux, la shell por defecto: $SHELL.
#[cfg(not(windows))]
fn shell() -> Option<tty::Shell> {
    None
}

/// Carpeta inicial: el primer argumento (`novaterm ~/proyecto`), si no la variable de entorno
/// `NOVATERM_DIR` y si no el home. Se ignoran las que no sean una carpeta.
fn start_dir() -> Option<PathBuf> {
    first_dir([std::env::args_os().nth(1), std::env::var_os("NOVATERM_DIR")]).or_else(home_dir)
}

/// La primera de las opciones que sea una carpeta que existe.
fn first_dir(options: [Option<OsString>; 2]) -> Option<PathBuf> {
    options.into_iter().flatten().map(PathBuf::from).find(|p| p.is_dir())
}

fn home_dir() -> Option<std::path::PathBuf> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var).map(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_dir_order() {
        let arg = std::env::temp_dir();
        let var = std::env::current_dir().unwrap();
        let missing = arg.join("novaterm-no-existe");
        let first = |a: Option<&PathBuf>, b: Option<&PathBuf>| {
            first_dir([a.map(|p| p.clone().into_os_string()), b.map(|p| p.clone().into_os_string())])
        };

        assert_eq!(first(Some(&arg), Some(&var)), Some(arg.clone()));
        assert_eq!(first(None, Some(&var)), Some(var.clone()));
        assert_eq!(first(Some(&missing), Some(&var)), Some(var.clone()));
        assert_eq!(first(None, Some(&missing)), None);
        assert_eq!(first(None, None), None);
    }
}
