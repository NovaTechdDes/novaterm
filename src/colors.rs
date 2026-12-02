//! Paleta de colores y conversión de colores de la terminal a píxeles.

use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};

/// Colores de la interfaz (fuera de la terminal).
pub const UI_BG: u32 = 0x161821;
pub const UI_TAB_ACTIVE: u32 = 0x1e2030;
pub const UI_TAB_HOVER: u32 = 0x24273a;
pub const UI_TEXT: u32 = 0xc8d3f5;
pub const UI_TEXT_DIM: u32 = 0x7a88cf;
pub const UI_ACCENT: u32 = 0xd97757; // tono naranja, en honor a Claude
pub const SELECTION_BG: u32 = 0x364a82;

const FOREGROUND: u32 = 0xc8d3f5;
const BACKGROUND: u32 = 0x1e2030;
const CURSOR: u32 = 0xd97757;

/// 16 colores ANSI básicos.
const ANSI: [u32; 16] = [
    0x1b1d2b, // negro
    0xff757f, // rojo
    0xc3e88d, // verde
    0xffc777, // amarillo
    0x82aaff, // azul
    0xc099ff, // magenta
    0x86e1fc, // cian
    0xc8d3f5, // blanco
    0x636da6, // negro brillante
    0xff8d94, // rojo brillante
    0xc7fb6d, // verde brillante
    0xffd8ab, // amarillo brillante
    0x9ab8ff, // azul brillante
    0xcaabff, // magenta brillante
    0xb2ebff, // cian brillante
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

/// Atenúa un color (≈ 66 %).
pub fn dim(c: u32) -> u32 {
    let f = |v: u32| (v * 2 / 3) & 0xff;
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
