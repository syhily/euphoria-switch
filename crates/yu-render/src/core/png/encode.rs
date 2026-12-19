use std::fs;
use std::io;
use std::path::Path;

use rusty_png::BitDepth;
use rusty_png::ColorType;
use rusty_png::Compression;
use rusty_png::Encoder;
use rusty_png::EncodingError;
use rusty_png::FilterType;

use crate::core::surface::Surface;

pub fn png_bytes(surface: &Surface) -> Result<Vec<u8>, EncodingError> {
    let mut out = Vec::new();
    {
        let mut encoder = Encoder::new(&mut out, surface.width, surface.height);
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(BitDepth::Eight);
        encoder.set_compression(Compression::Fast);
        encoder.set_filter(FilterType::NoFilter);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&surface.rgba)?;
        writer.finish()?;
    }
    Ok(out)
}

pub fn write_png(path: impl AsRef<Path>, surface: &Surface) -> io::Result<()> {
    let bytes = png_bytes(surface).map_err(io::Error::other)?;
    fs::write(path, bytes)
}
