//! Búsqueda literal en la pantalla y el historial de una sesión.

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Boundary, Column, Direction, Point, Side};
use alacritty_terminal::term::{
    Term,
    search::{Match, RegexSearch},
};

pub struct Search {
    pub session_id: u64,
    pub query: String,
    pub current: Option<Match>,
    pub checked: bool,
    regex: Option<RegexSearch>,
}

impl Search {
    pub fn new(session_id: u64) -> Self {
        Self {
            session_id,
            query: String::new(),
            current: None,
            checked: false,
            regex: None,
        }
    }

    pub fn compile(&mut self) {
        self.current = None;
        self.checked = false;
        self.regex = if self.query.is_empty() {
            None
        } else {
            RegexSearch::new(&literal(&self.query)).ok()
        };
    }

    pub fn find<T>(&mut self, term: &Term<T>, direction: Direction) {
        let Some(regex) = self.regex.as_mut() else {
            return;
        };
        let (origin, side) = match (direction, &self.current) {
            (Direction::Right, Some(found)) => {
                (found.end().add(term, Boundary::None, 1), Side::Left)
            }
            (Direction::Left, Some(found)) => {
                (found.start().sub(term, Boundary::None, 1), Side::Right)
            }
            (Direction::Right, None) => (Point::new(term.topmost_line(), Column(0)), Side::Left),
            (Direction::Left, None) => (
                Point::new(term.bottommost_line(), Column(term.columns() - 1)),
                Side::Right,
            ),
        };
        self.current = term.search_next(regex, origin, direction, side, None);
        self.checked = true;
    }

    pub fn invalidate(&mut self) {
        self.current = None;
        self.checked = false;
    }
}

fn literal(query: &str) -> String {
    let mut patron = String::new();
    for caracter in query.chars() {
        if matches!(
            caracter,
            '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$'
        ) {
            patron.push('\\');
        }
        patron.push(caracter);
    }
    patron
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::TermSize;
    use alacritty_terminal::{event::VoidListener, index::Line, term::Config};

    #[test]
    fn busca_literal_y_recorre_en_ambos_sentidos() {
        let mut term = Term::new(
            Config::default(),
            &TermSize { cols: 16, rows: 3 },
            VoidListener,
        );
        for line in [Line(0), Line(2)] {
            for (columna, c) in "ab[1].log".chars().enumerate() {
                term.grid_mut()[line][Column(columna)].c = c;
            }
        }
        let mut busqueda = Search::new(1);
        busqueda.query = "[1].log".into();
        busqueda.compile();
        busqueda.find(&term, Direction::Left);
        assert_eq!(busqueda.current.as_ref().unwrap().start().line, Line(2));
        busqueda.find(&term, Direction::Right);
        assert_eq!(busqueda.current.as_ref().unwrap().start().line, Line(0));
        busqueda.find(&term, Direction::Left);
        assert_eq!(busqueda.current.as_ref().unwrap().start().line, Line(2));
        busqueda.query = "ausente".into();
        busqueda.compile();
        busqueda.find(&term, Direction::Left);
        assert!(busqueda.current.is_none());
    }
}
