mod compose;
mod paint;
mod renderer;

use std::sync::Arc;

pub use compose::compose_glyph;
use paint::sample_bilinear;
pub use renderer::FontRenderer;
use yu_diag::Boundary;

use crate::color::Rgb;
use crate::color::Rgba;
use crate::image::GlyphImage;
use crate::style::Gradation;

const FALLBACK_MEMO_CAP: usize = 4096;

#[must_use]
pub fn gradation_t(gradation: Gradation, u: f32, v: f32) -> f32 {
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

#[must_use]

pub fn rotate_image(img: &GlyphImage, degrees: f32) -> GlyphImage {
    if degrees == 0.0 || img.is_empty() {
        return img.clone();
    }
    let rad = degrees.to_radians();
    let (sin, cos) = rad.sin_cos();
    let corners = [
        (img.left as f32, img.top as f32),
        ((img.left + img.width as i32) as f32, img.top as f32),
        (img.left as f32, (img.top + img.height as i32) as f32),
        (
            (img.left + img.width as i32) as f32,
            (img.top + img.height as i32) as f32,
        ),
    ];
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for (x, y) in corners {
        let rx = x * cos - y * sin;
        let ry = x * sin + y * cos;
        min_x = min_x.min(rx);
        min_y = min_y.min(ry);
        max_x = max_x.max(rx);
        max_y = max_y.max(ry);
    }
    let left = min_x.floor() as i32;
    let top = min_y.floor() as i32;
    let width = (max_x.ceil() as i32 - left).max(1) as u32;
    let height = (max_y.ceil() as i32 - top).max(1) as u32;
    let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
    for dy in 0..height {
        for dx in 0..width {
            let rx = left as f32 + dx as f32 + 0.5;
            let ry = top as f32 + dy as f32 + 0.5;

            let x = rx * cos + ry * sin;
            let y = -rx * sin + ry * cos;
            if let Some((p, _)) = sample_bilinear(img, x, y) {
                let di = ((dy * width + dx) * 4) as usize;
                rgba[di..di + 4].copy_from_slice(&p.to_array());
            }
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
