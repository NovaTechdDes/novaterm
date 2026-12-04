//! Caracteres de bloque (`█ ▀ ▄ ▌ ▚ ░`...) dibujados como rectángulos exactos.
//!
//! La fuente los dibuja con bordes suavizados y sin llenar la celda, y entre celda y celda quedan
//! rayas. Con eso los códigos QR (por ejemplo, el de Expo) no se pueden leer con el teléfono.

use crate::colors;
use crate::render::Frame;

/// Dibuja `c` si es un carácter de bloque. Devuelve `false` si tiene que dibujarlo la fuente.
pub fn draw(frame: &mut Frame, c: char, x: usize, y: usize, w: usize, h: usize, fg: u32, bg: u32) -> bool {
    let code = c as u32;
    // Octavos de celda, redondeados y de al menos 1 píxel.
    let part = |size: usize, n: u32| ((size * n as usize + 4) / 8).max(1);
    match code {
        0x2580 => frame.fill_rect(x, y, w, h / 2, fg),
        // ▄ empieza justo donde termina ▀.
        0x2584 => frame.fill_rect(x, y + h / 2, w, h - h / 2, fg),
        0x2581..=0x2588 => {
            let n = part(h, code - 0x2580);
            frame.fill_rect(x, y + h - n, w, n, fg);
        }
        0x258c => frame.fill_rect(x, y, w / 2, h, fg),
        0x2589..=0x258f => frame.fill_rect(x, y, part(w, 0x2590 - code), h, fg),
        0x2590 => frame.fill_rect(x + w / 2, y, w - w / 2, h, fg),
        0x2591..=0x2593 => {
            let alpha = [64, 128, 192][(code - 0x2591) as usize];
            frame.fill_rect(x, y, w, h, colors::blend(bg, fg, alpha));
        }
        0x2594 => frame.fill_rect(x, y, w, part(h, 1), fg),
        0x2595 => {
            let n = part(w, 1);
            frame.fill_rect(x + w - n, y, n, h, fg);
        }
        // Cuadrantes: bit 0 arriba izq., bit 1 arriba der., bit 2 abajo izq., bit 3 abajo der.
        0x2596..=0x259f => {
            const MASKS: [u32; 10] = [4, 8, 1, 13, 9, 7, 11, 2, 6, 14];
            mosaic(frame, MASKS[(code - 0x2596) as usize], 2, x, y, w, h, fg);
        }
        // Sextantes (2x3), con los bits en el mismo orden. Unicode se saltea ▌ (21) y ▐ (42).
        0x1fb00..=0x1fb3b => {
            let mut mask = code - 0x1fb00 + 1;
            if mask >= 21 {
                mask += 1;
            }
            if mask >= 42 {
                mask += 1;
            }
            mosaic(frame, mask, 3, x, y, w, h, fg);
        }
        _ => return false,
    }
    true
}

/// Celda dividida en 2 columnas y `rows` filas; cada bit de `mask` pinta una parte.
fn mosaic(frame: &mut Frame, mask: u32, rows: usize, x: usize, y: usize, w: usize, h: usize, fg: u32) {
    for i in 0..2 * rows {
        if mask & (1 << i) == 0 {
            continue;
        }
        let (col, row) = (i % 2, i / 2);
        let (x0, x1) = (w * col / 2, w * (col + 1) / 2);
        let (y0, y1) = (h * row / rows, h * (row + 1) / rows);
        frame.fill_rect(x + x0, y + y0, x1 - x0, y1 - y0, fg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dibuja en una celda de 9x19 (medidas impares, el caso difícil) y devuelve qué se pintó.
    fn cell(c: char) -> Vec<bool> {
        let mut buf = vec![0u32; 9 * 19];
        let mut frame = Frame { buf: &mut buf, w: 9, h: 19 };
        assert!(draw(&mut frame, c, 0, 0, 9, 19, 0xffffff, 0), "{c} no se dibujó");
        buf.iter().map(|&p| p != 0).collect()
    }

    #[test]
    fn full_block_fills_cell() {
        assert!(cell('█').iter().all(|&p| p));
    }

    #[test]
    fn complementary_blocks_fit_exactly() {
        for (a, b) in [('▀', '▄'), ('▌', '▐'), ('▘', '▟'), ('▝', '▙'), ('▖', '▜'), ('▗', '▛'), ('▚', '▞'), ('🬀', '🬻'), ('🬓', '🬨'), ('🬔', '🬧'), ('🬞', '🬝')] {
            let fits = cell(a).iter().zip(cell(b)).all(|(&p, q)| p != q);
            assert!(fits, "{a} y {b} se pisan o dejan un hueco");
        }
    }

    #[test]
    fn letters_use_the_font() {
        let mut buf = vec![0u32; 4];
        let mut frame = Frame { buf: &mut buf, w: 2, h: 2 };
        assert!(!draw(&mut frame, 'A', 0, 0, 2, 2, 1, 0));
        assert!(!draw(&mut frame, '─', 0, 0, 2, 2, 1, 0));
    }
}
