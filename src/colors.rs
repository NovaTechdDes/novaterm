//! Paleta de colores y conversión de colores de la terminal a píxeles.

use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};

/// Colores de la interfaz (fuera de la terminal).
pub const UI_BG: u32 = 0x161821;
pub const UI_TAB_ACTIVE: u32 = 0x1a1c2a;
pub const UI_TAB_HOVER: u32 = 0x24273a;
pub const UI_TEXT: u32 = 0xc8d3f5;
pub const UI_TEXT_DIM: u32 = 0x7a88cf;
pub const UI_ACCENT: u32 = 0xd97757; // tono naranja, en honor a Claude
pub const UI_ACCENT_HOVER: u32 = 0xe8956f;
pub const SELECTION_BG: u32 = 0x3d5aa8;
/// Enlace bajo el ratón.
pub const LINK_FG: u32 = 0x94c0ff;
pub const LINK_BG: u32 = 0x2b3a63;

const FOREGROUND: u32 = 0xeef1ff;
const BACKGROUND: u32 = 0x1a1c2a;
const CURSOR: u32 = 0xff8a5c;

/// 16 colores ANSI básicos (tonos vivos para buen contraste sobre fondo oscuro).
const ANSI: [u32; 16] = [
    0x1b1d2b, // negro
    0xff6b78, // rojo
    0xb5f06a, // verde
    0xffd166, // amarillo
    0x6fa8ff, // azul
    0xc98bff, // magenta
    0x5ee0ff, // cian
    0xe4e9ff, // blanco
    0x8a94c8, // negro brillante (gris de comentarios / texto secundario)
    0xff8f99, // rojo brillante
    0xcbff7a, // verde brillante
    0xffe08a, // amarillo brillante
    0x94c0ff, // azul brillante
    0xdaa8ff, // magenta brillante
    0x9cefff, // cian brillante
    0xffffff, // blanco brillante
];

pub const DEFAULT_BG: u32 = BACKGROUND;

/// Paleta completa (índices 0..269) igual que la que usa alacritty_terminal.
pub struct Palette {
    table: [u32; 269],
}

impl Palette {
    pub fn new() -> Self {
        let mut table = [0u32; 269];
        table[..16].copy_from_slice(&ANSI);

        // Cubo de color 6x6x6 (16..232).
        let level = |v: u32| if v == 0 { 0 } else { v * 40 + 55 };
        for i in 0..216u32 {
            let (r, g, b) = (level(i / 36), level((i / 6) % 6), level(i % 6));
            table[16 + i as usize] = (r << 16) | (g << 8) | b;
        }
        // Escala de grises (232..256).
        for i in 0..24u32 {
            let v = 8 + i * 10;
            table[232 + i as usize] = (v << 16) | (v << 8) | v;
        }

        table[NamedColor::Foreground as usize] = FOREGROUND;
        table[NamedColor::Background as usize] = BACKGROUND;
        table[NamedColor::Cursor as usize] = CURSOR;
        // Colores atenuados (DimBlack..DimWhite).
        for i in 0..8 {
            table[NamedColor::DimBlack as usize + i] = dim(ANSI[i]);
        }
        table[NamedColor::BrightForeground as usize] = 0xffffff;
        table[NamedColor::DimForeground as usize] = dim(FOREGROUND);

        Palette { table }
    }

    /// Resuelve un color de celda, respetando los cambios hechos por programas (OSC 4).
    pub fn resolve(&self, color: Color, term_colors: &Colors) -> u32 {
        match color {
            Color::Spec(rgb) => rgb_u32(rgb),
            Color::Named(n) => self.index(n as usize, term_colors),
            Color::Indexed(i) => self.index(i as usize, term_colors),
        }
    }

    pub fn index(&self, i: usize, term_colors: &Colors) -> u32 {
        match term_colors[i] {
            Some(rgb) => rgb_u32(rgb),
            None => self.table.get(i).copied().unwrap_or(FOREGROUND),
        }
    }

    pub fn rgb(&self, i: usize, term_colors: &Colors) -> Rgb {
        let c = self.index(i, term_colors);
        Rgb { r: (c >> 16) as u8, g: (c >> 8) as u8, b: c as u8 }
    }
}

pub fn rgb_u32(rgb: Rgb) -> u32 {
    ((rgb.r as u32) << 16) | ((rgb.g as u32) << 8) | rgb.b as u32
}

/// Atenúa un color (≈ 75 %, suave para que el texto atenuado siga siendo legible).
pub fn dim(c: u32) -> u32 {
    let f = |v: u32| (v * 3 / 4) & 0xff;
    (f(c >> 16) << 16) | (f((c >> 8) & 0xff) << 8) | f(c & 0xff)
}

/// Mezcla dos colores según la cobertura `a` (0..=255).
#[inline]
pub fn blend(bg: u32, fg: u32, a: u8) -> u32 {
    if a == 255 {
        return fg;
    }
    let a = a as u32;
    let inv = 255 - a;
    let ch = |shift: u32| {
        let b = (bg >> shift) & 0xff;
        let f = (fg >> shift) & 0xff;
        ((f * a + b * inv + 127) / 255) << shift
    };
    ch(16) | ch(8) | ch(0)
}
