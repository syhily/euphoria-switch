use std::fs;
use std::io;
use std::path::Path;

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder};

use crate::core::surface::Surface;

pub fn png_bytes(surface: &Surface) -> Result<Vec<u8>, image::ImageError> {
    let mut out = Vec::new();
    let encoder =
        PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::NoFilter);
    encoder.write_image(
        &surface.rgba,
        surface.width,
        surface.height,
        ExtendedColorType::Rgba8,
    )?;
    Ok(out)
}

pub fn write_png(path: impl AsRef<Path>, surface: &Surface) -> io::Result<()> {
    let bytes = png_bytes(surface).map_err(io::Error::other)?;
    fs::write(path, bytes)
}
