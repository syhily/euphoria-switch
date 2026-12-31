mod compose;
mod paint;
mod prefetch;
mod renderer;

pub use prefetch::GlyphPrefetch;
pub use prefetch::PrefetchJob;
pub use renderer::FontRenderer;

use crate::GlyphImage;
use crate::style::Gradation;

const FALLBACK_MEMO_CAP: usize = 4096;

#[must_use]
fn gradation_t(gradation: Gradation, u: f32, v: f32) -> f32 {
    let octant = match gradation {
        Gradation::None => 0,
        Gradation::Direction { octant } => octant,
    };
    match octant {
        1 => v,
        2 => 1.0 - v,
        3 => u,
        4 => 1.0 - u,
        5 => (u + v) * 0.5,
        6 => (u + 1.0 - v) * 0.5,
        7 => (1.0 - u + v) * 0.5,
        8 => (2.0 - u - v) * 0.5,
        _ => 0.0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CellRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[must_use]
fn rotate_quarter(img: &GlyphImage, cell: CellRect) -> GlyphImage {
    if img.is_empty() {
        return img.clone();
    }
    let width = img.height;
    let height = img.width;
    let left = cell.x + cell.y + (cell.width + cell.height) / 2 - 1 - (img.top + img.height as i32 - 1);
    let top = cell.y - cell.x + (cell.height - cell.width) / 2 + img.left;
    let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
    for row in 0..img.height {
        for col in 0..img.width {
            let src = ((row * img.width + col) * 4) as usize;
            let dst = ((col * width + (img.height - 1 - row)) * 4) as usize;
            rgba[dst..dst + 4].copy_from_slice(&img.rgba[src..src + 4]);
        }
    }
    GlyphImage {
        width,
        height,
        left,
        top,
        advance: img.advance,
        rgba,
    }
}
