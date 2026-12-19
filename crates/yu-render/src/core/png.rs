use std::fs;
use std::io;
use std::path::Path;

use rusty_png::BitDepth;
use rusty_png::ColorType;
use rusty_png::Compression;
use rusty_png::Decoder;
use rusty_png::Encoder;
use rusty_png::EncodingError;
use rusty_png::FilterType;
use rusty_png::Transformations;

use crate::core::surface::Surface;
use crate::core::texture::Texture;

const MAX_PIXELS: u64 = 64 * 1024 * 1024;

pub fn decode(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut decoder = Decoder::new(bytes);
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16 | Transformations::ALPHA);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let (width, height) = reader.info().size();
    if width == 0 || height == 0 {
        return Err("size is 0".to_string());
    }
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(format!("{width}x{height} exceeds the {MAX_PIXELS} pixel limit"));
    }
    let (color, depth) = reader.output_color_type();
    if depth != BitDepth::Eight {
        return Err(format!("{color:?} at {depth:?} is not reduced to 8 bits"));
    }
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let rgba = to_rgba(&buf, frame.color_type, frame.width, frame.height)?;
    Ok((frame.width, frame.height, rgba))
}

pub fn decode_texture(bytes: &[u8]) -> Result<Texture, String> {
    let (width, height, rgba) = decode(bytes)?;
    Ok(Texture { width, height, rgba })
}

fn to_rgba(buf: &[u8], color: ColorType, width: u32, height: u32) -> Result<Vec<u8>, String> {
    let pixels = width as usize * height as usize;
    match color {
        ColorType::Rgba => Ok(buf.to_vec()),
        ColorType::Rgb => {
            expect_len(buf, pixels * 3)?;
            let mut rgba = Vec::with_capacity(pixels * 4);
            for px in buf.chunks_exact(3) {
                rgba.extend_from_slice(px);
                rgba.push(255);
            }
            Ok(rgba)
        }
        ColorType::Grayscale => {
            expect_len(buf, pixels)?;
            let mut rgba = Vec::with_capacity(pixels * 4);
            for &g in buf {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
            Ok(rgba)
        }
        ColorType::GrayscaleAlpha => {
            expect_len(buf, pixels * 2)?;
            let mut rgba = Vec::with_capacity(pixels * 4);
            for px in buf.chunks_exact(2) {
                rgba.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
            Ok(rgba)
        }
        ColorType::Indexed => Err("palette output after EXPAND".to_string()),
    }
}

fn expect_len(buf: &[u8], len: usize) -> Result<(), String> {
    if buf.len() == len {
        Ok(())
    } else {
        Err(format!("decoded {} bytes, expected {len}", buf.len()))
    }
}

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
