//! Carga de fuentes y caché de glifos rasterizados.
//!
//! La fuente principal va incluida dentro del binario y se lee sin copiarla.
//! Si falta algún símbolo (por ejemplo algunos de Claude Code), se cargan
//! fuentes del sistema como respaldo, pero solo la primera vez que hacen falta.
//! Cada glifo se rasteriza una sola vez y se guarda en caché.

use std::collections::HashMap;

use ab_glyph::{Font, FontArc, FontVec, GlyphId, PxScale, ScaleFont, point};

const REGULAR: &[u8] = include_bytes!("../assets/fonts/DejaVuSansMono.ttf");
const BOLD: &[u8] = include_bytes!("../assets/fonts/DejaVuSansMono-Bold.ttf");

/// Exponente aplicado a la cobertura de cada píxel (< 1 = trazos más gruesos y vivos).
const TEXT_GAMMA: f32 = 0.7;

/// Fuentes de respaldo que se buscan en el sistema (si existen).
#[cfg(windows)]
const FALLBACK_PATHS: &[&str] = &[
    "C:\\Windows\\Fonts\\seguisym.ttf",
    "C:\\Windows\\Fonts\\consola.ttf",
    "C:\\Windows\\Fonts\\segoeui.ttf",
    "C:\\Windows\\Fonts\\msgothic.ttc",
    "C:\\Windows\\Fonts\\msyh.ttc",
];

#[cfg(not(windows))]
const FALLBACK_PATHS: &[&str] = &[
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
    "/usr/share/fonts/truetype/noto/NotoSansSymbols-Regular.ttf",
    "/usr/share/fonts/truetype/noto/NotoSansMono-Regular.ttf",
    "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
];

/// Estado de carga de cada fuente de respaldo.
enum Fallback {
    NotLoaded,
    Missing,
    Loaded(FontArc),
}

/// Glifo ya rasterizado. `left`/`top` son relativos a la esquina superior
/// izquierda de la celda; `bitmap` es la cobertura (0..=255) fila a fila.
pub struct Glyph {
    pub left: i32,
    pub top: i32,
    pub width: usize,
    pub height: usize,
    pub bitmap: Vec<u8>,
}

pub struct Fonts {
    regular: FontArc,
    bold: FontArc,
    /// Una entrada por ruta de `FALLBACK_PATHS`; cada una se carga solo cuando hace falta.
    fallbacks: Vec<Fallback>,
    /// Tamaño "em" en píxeles físicos.
    pub px: f32,
    pub cell_w: usize,
    pub cell_h: usize,
    /// Distancia desde arriba de la celda hasta la línea base.
    pub baseline: usize,
    cache: HashMap<(char, bool), Glyph>,
}

/// Escala de ab_glyph equivalente a un tamaño "em" en píxeles.
fn scale_for(font: &FontArc, px: f32) -> PxScale {
    let upem = font.units_per_em().unwrap_or(1000.0);
    PxScale::from(px * font.height_unscaled() / upem)
}

impl Fonts {
    pub fn new(px: f32) -> Self {
        let mut fonts = Fonts {
            regular: FontArc::try_from_slice(REGULAR).expect("fuente regular inválida"),
            bold: FontArc::try_from_slice(BOLD).expect("fuente negrita inválida"),
            fallbacks: FALLBACK_PATHS.iter().map(|_| Fallback::NotLoaded).collect(),
            px,
            cell_w: 1,
            cell_h: 1,
            baseline: 1,
            cache: HashMap::new(),
        };
        fonts.set_size(px);
        fonts
    }

    /// Cambia el tamaño de letra y recalcula el tamaño de celda.
    pub fn set_size(&mut self, px: f32) {
        self.px = px.clamp(6.0, 96.0);
        self.cache.clear();

        let scaled = self.regular.as_scaled(scale_for(&self.regular, self.px));
        let advance = scaled.h_advance(self.regular.glyph_id('M'));
        let (ascent, descent, gap) = (scaled.ascent(), scaled.descent(), scaled.line_gap());

        self.cell_w = advance.round().max(1.0) as usize;
        self.cell_h = (ascent - descent + gap).ceil().max(1.0) as usize;
        self.baseline = (ascent + gap / 2.0).round() as usize;
    }

    /// Devuelve el glifo (rasterizándolo la primera vez).
    pub fn glyph(&mut self, c: char, bold: bool) -> &Glyph {
        if !self.cache.contains_key(&(c, bold)) {
            let glyph = self.rasterize(c, bold);
            self.cache.insert((c, bold), glyph);
        }
        &self.cache[&(c, bold)]
    }

    /// Busca `c` en las fuentes de respaldo, cargándolas en orden solo hasta encontrarlo.
    fn find_fallback(&mut self, c: char) -> Option<FontArc> {
        for (slot, path) in self.fallbacks.iter_mut().zip(FALLBACK_PATHS) {
            if let Fallback::NotLoaded = slot {
                *slot = std::fs::read(path)
                    .ok()
                    .and_then(|data| FontVec::try_from_vec_and_index(data, 0).ok())
                    .map_or(Fallback::Missing, |f| Fallback::Loaded(FontArc::new(f)));
            }
            if let Fallback::Loaded(font) = slot {
                if font.glyph_id(c) != GlyphId(0) {
                    return Some(font.clone());
                }
            }
        }
        None
    }

    fn rasterize(&mut self, c: char, bold: bool) -> Glyph {
        let primary = if bold { self.bold.clone() } else { self.regular.clone() };
        let font = if primary.glyph_id(c) != GlyphId(0) {
            primary
        } else {
            self.find_fallback(c).unwrap_or(primary)
        };

        let glyph = font
            .glyph_id(c)
            .with_scale_and_position(scale_for(&font, self.px), point(0.0, self.baseline as f32));
        let Some(outlined) = font.outline_glyph(glyph) else {
            return Glyph { left: 0, top: 0, width: 0, height: 0, bitmap: Vec::new() };
        };
        let bounds = outlined.px_bounds();
        let width = bounds.width() as usize;
        let height = bounds.height() as usize;
        let mut bitmap = vec![0u8; width * height];
        outlined.draw(|x, y, coverage| {
            let i = y as usize * width + x as usize;
            if i < bitmap.len() {
                // Curva de contraste: engrosa los trazos finos del antialiasing para
                // que el texto se vea más nítido y brillante sobre fondo oscuro.
                bitmap[i] = (coverage.clamp(0.0, 1.0).powf(TEXT_GAMMA) * 255.0).round() as u8;
            }
        });
        Glyph { left: bounds.min.x as i32, top: bounds.min.y as i32, width, height, bitmap }
    }
}
