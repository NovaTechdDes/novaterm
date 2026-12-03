//! Enlaces web en la terminal: los encuentra en el texto y los abre en el navegador.

use std::ops::{Range, RangeInclusive};
use std::process::{Command, Stdio};

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::Term;
use alacritty_terminal::term::cell::Flags;

/// Filas que se miran hacia arriba y hacia abajo si el enlace ocupa más de una.
const MAX_ROWS: i32 = 20;

const SCHEMES: [&str; 2] = ["https://", "http://"];

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub url: String,
    /// Celdas que ocupa, para resaltarlas.
    pub cells: RangeInclusive<Point>,
}

/// El enlace que hay en una celda, si hay alguno.
pub fn link_at<T>(term: &Term<T>, point: Point) -> Option<Link> {
    let grid = term.grid();
    let last = Column(grid.columns() - 1);
    let wraps = |line: Line| grid[line][last].flags.contains(Flags::WRAPLINE);

    // Una línea larga ocupa varias filas: se junta entera.
    let (mut first_row, mut last_row) = (point.line, point.line);
    while first_row > grid.topmost_line() && point.line - first_row < MAX_ROWS && wraps(first_row - 1) {
        first_row -= 1;
    }
    while last_row < grid.bottommost_line() && last_row - point.line < MAX_ROWS && wraps(last_row) {
        last_row += 1;
    }

    let mut chars = Vec::new();
    let mut points = Vec::new();
    for line in first_row.0..=last_row.0 {
        for col in 0..grid.columns() {
            let p = Point::new(Line(line), Column(col));
            // Relleno de los caracteres anchos: no es texto.
            if grid[p].flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            chars.push(grid[p].c);
            points.push(p);
        }
    }
    let index = points.iter().rposition(|&p| p <= point)?;

    // Enlace puesto por el programa (OSC 8): el texto puede no ser la dirección.
    if let Some(hyperlink) = grid[points[index]].hyperlink() {
        let same = |p: &Point| grid[*p].hyperlink().as_ref() == Some(&hyperlink);
        let start = index - points[..index].iter().rev().take_while(|p| same(p)).count();
        let end = index + points[index + 1..].iter().take_while(|p| same(p)).count();
        let url = hyperlink.uri().to_string();
        return is_web(&url).then(|| Link { url, cells: points[start]..=points[end] });
    }

    let range = find_url(&chars, index)?;
    Some(Link { url: chars[range.clone()].iter().collect(), cells: points[range.start]..=points[range.end - 1] })
}

/// Solo direcciones web: un enlace no puede abrir archivos ni programas.
fn is_web(url: &str) -> bool {
    let chars: Vec<char> = url.chars().collect();
    scheme_len(&chars).is_some_and(|n| n < chars.len()) && chars.iter().all(|&c| is_url_char(c))
}

/// Largo de "http://" o "https://" si el texto empieza así.
fn scheme_len(chars: &[char]) -> Option<usize> {
    SCHEMES
        .iter()
        .find(|s| chars.len() >= s.len() && s.chars().zip(chars).all(|(a, b)| a == b.to_ascii_lowercase()))
        .map(|s| s.len())
}

fn is_url_char(c: char) -> bool {
    c.is_alphanumeric() || "-._~:/?#[]@!$&'()*+,;=%".contains(c)
}

/// Busca la dirección web que contiene la posición `index`.
fn find_url(chars: &[char], index: usize) -> Option<Range<usize>> {
    let mut start = 0;
    while start <= index {
        let after_word = start > 0 && chars[start - 1].is_alphanumeric();
        let Some(scheme) = scheme_len(&chars[start..]).filter(|_| !after_word) else {
            start += 1;
            continue;
        };
        let body = start + scheme;
        let len = chars[body..].iter().take_while(|&&c| is_url_char(c)).count();
        let end = trim_end(chars, body, body + len);
        if end > body && (start..end).contains(&index) {
            return Some(start..end);
        }
        start = end;
    }
    None
}

/// Quita del final lo que es puntuación de la frase: "(ver https://a.com)." -> "https://a.com".
fn trim_end(chars: &[char], body: usize, mut end: usize) -> usize {
    while end > body {
        let count = |c: char| chars[body..end].iter().filter(|&&x| x == c).count();
        let extra = match chars[end - 1] {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*' => true,
            // Un paréntesis que se abrió dentro de la dirección sí es parte de ella.
            ')' => count(')') > count('('),
            ']' => count(']') > count('['),
            '(' | '[' => true,
            _ => false,
        };
        if !extra {
            break;
        }
        end -= 1;
    }
    end
}

/// Abre la dirección en el navegador predeterminado.
pub fn open(url: &str) {
    if !is_web(url) {
        return;
    }
    // Sin pasar por una shell: los `&` de la dirección no se interpretan.
    let mut cmd = if cfg!(windows) {
        let mut cmd = Command::new("rundll32");
        cmd.arg("url.dll,FileProtocolHandler");
        cmd
    } else {
        Command::new("xdg-open")
    };
    cmd.arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    match cmd.spawn() {
        // Se espera en otro hilo para no dejar un proceso zombi en Linux.
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(e) => eprintln!("No se pudo abrir el enlace: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::Processor;

    use crate::session::TermSize;

    fn url_in(text: &str, at: &str) -> Option<String> {
        let chars: Vec<char> = text.chars().collect();
        let index = text[..text.find(at).unwrap()].chars().count();
        find_url(&chars, index).map(|r| chars[r].iter().collect())
    }

    fn term(cols: usize, text: &str) -> Term<VoidListener> {
        let mut term = Term::new(Config::default(), &TermSize { cols, rows: 5 }, VoidListener);
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, text.as_bytes());
        term
    }

    fn url_at(term: &Term<VoidListener>, line: i32, col: usize) -> Option<String> {
        link_at(term, Point::new(Line(line), Column(col))).map(|l| l.url)
    }

    #[test]
    fn finds_urls_in_text() {
        assert_eq!(url_in("ver https://a.com/x?b=1&c=2 hoy", "b=1").unwrap(), "https://a.com/x?b=1&c=2");
        assert_eq!(url_in("http://localhost:3000/", "local").unwrap(), "http://localhost:3000/");
        assert_eq!(url_in("(https://a.com).", "a.com").unwrap(), "https://a.com");
        assert_eq!(url_in("https://a.com/b_(c)", "b_").unwrap(), "https://a.com/b_(c)");
        assert_eq!(url_in("│https://a.com│", "a.com").unwrap(), "https://a.com");
        assert_eq!(url_in("https://a.com y https://b.com", "b.com").unwrap(), "https://b.com");
        assert_eq!(url_in("ver https://a.com hoy", "hoy"), None);
        assert_eq!(url_in("https:// nada", "https"), None);
        assert_eq!(url_in("xhttps://a.com", "a.com"), None);
        assert_eq!(url_in("file:///c:/x.exe", "x.exe"), None);
    }

    #[test]
    fn joins_wrapped_rows() {
        let t = term(10, "a https://nova.com/largo fin");
        for (line, col) in [(0, 5), (1, 0), (2, 1)] {
            assert_eq!(url_at(&t, line, col).unwrap(), "https://nova.com/largo");
        }
        assert_eq!(url_at(&t, 0, 0), None);
        assert_eq!(url_at(&t, 4, 9), None);
    }

    #[test]
    fn osc8_only_opens_web() {
        let t = term(40, "\x1b]8;;https://a.com\x1b\\aca\x1b]8;;\x1b\\ no \x1b]8;;file:///x.exe\x1b\\mal\x1b]8;;\x1b\\");
        let link = link_at(&t, Point::new(Line(0), Column(1))).unwrap();
        assert_eq!(link.url, "https://a.com");
        assert_eq!(link.cells, Point::new(Line(0), Column(0))..=Point::new(Line(0), Column(2)));
        assert_eq!(url_at(&t, 0, 4), None);
        assert_eq!(url_at(&t, 0, 8), None);
    }
}
