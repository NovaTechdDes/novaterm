use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::selection::SelectionType;
use alacritty_terminal::term::{Term, cell::Flags};

pub fn selection_text<T>(term: &Term<T>) -> Option<String> {
    let selection = term.selection.as_ref()?;
    if selection.ty == SelectionType::Block {
        return term.selection_to_string();
    }

    let range = selection.to_range(term)?;
    let mut start = range.start;
    let mut text = String::new();
    let grid = term.grid();
    let last = grid.last_column();

    for row in range.start.line.0..range.end.line.0 {
        let line = Line(row);
        let cells = &grid[line];
        // Algunas aplicaciones rellenan la fila hasta el margen derecho.
        // Un ajuste de línea normal puede cortar justo después de un espacio.
        let first = if line == start.line {
            start.column.0
        } else {
            0
        };
        if cells[last].flags.contains(Flags::WRAPLINE)
            && cells[last].c == ' '
            && !cells[last]
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            let padding = cells[Column(first)..]
                .iter()
                .rev()
                .take_while(|cell| {
                    cell.c == ' '
                        && cell.zerowidth().is_none()
                        && !cell
                            .flags
                            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                })
                .count();
            if padding >= 2 {
                let segment = term.bounds_to_string(start, Point::new(line, last));
                text.push_str(segment.trim_end_matches(' '));
                text.push('\n');
                start = Point::new(line + 1i32, Column(0));
            }
        }
    }

    if text.is_empty() {
        return term.selection_to_string();
    }

    text.push_str(&term.bounds_to_string(start, range.end));
    if selection.ty == SelectionType::Lines {
        text.push('\n');
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::TermSize;
    use alacritty_terminal::{
        event::VoidListener, index::Side, selection::Selection, term::Config,
    };

    #[test]
    fn conserva_la_sangria_y_separa_filas_con_relleno() {
        let mut term = Term::new(
            Config::default(),
            &TermSize { cols: 8, rows: 4 },
            VoidListener,
        );
        for (row, content) in ["uno", "  dos de", " largo"].into_iter().enumerate() {
            for (col, c) in content.chars().enumerate() {
                term.grid_mut()[Line(row as i32)][Column(col)].c = c;
            }
        }
        for row in [0, 1] {
            term.grid_mut()[Line(row)][Column(7)]
                .flags
                .insert(Flags::WRAPLINE);
        }
        let mut selection = Selection::new(
            SelectionType::Simple,
            Point::new(Line(0), Column(0)),
            Side::Left,
        );
        selection.update(Point::new(Line(2), Column(5)), Side::Right);
        term.selection = Some(selection);
        assert_eq!(
            selection_text(&term).as_deref(),
            Some("uno\n  dos de largo")
        );
    }
}
