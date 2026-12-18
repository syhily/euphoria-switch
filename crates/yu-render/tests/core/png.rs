use rusty_png::{BitDepth, ColorType, Encoder};
use yu_render::core::png::{decode, decode_texture, png_bytes, write_png};
use yu_render::core::Surface;

fn encode(
    width: u32,
    height: u32,
    color: ColorType,
    depth: BitDepth,
    data: &[u8],
    palette: Option<&[u8]>,
    trns: Option<&[u8]>,
) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = Encoder::new(&mut out, width, height);
        encoder.set_color(color);
        encoder.set_depth(depth);
        if let Some(palette) = palette {
            encoder.set_palette(palette);
        }
        if let Some(trns) = trns {
            encoder.set_trns(trns);
        }
        let mut writer = encoder.write_header().expect("write png header");
        writer.write_image_data(data).expect("write png data");
    }
    out
}

fn rgba(pixels: &[[u8; 4]]) -> Vec<u8> {
    pixels.iter().flat_map(|px| px.iter().copied()).collect()
}

#[test]
fn rgba8_passes_through() {
    let pixels = [
        [1, 2, 3, 4],
        [5, 6, 7, 8],
        [9, 10, 11, 12],
        [13, 14, 15, 16],
    ];
    let png = encode(
        2,
        2,
        ColorType::Rgba,
        BitDepth::Eight,
        &rgba(&pixels),
        None,
        None,
    );
    let (w, h, data) = decode(&png).expect("decode rgba8");
    assert_eq!((w, h), (2, 2));
    assert_eq!(data, rgba(&pixels));
}

#[test]
fn rgb8_gains_an_opaque_alpha() {
    let png = encode(
        2,
        1,
        ColorType::Rgb,
        BitDepth::Eight,
        &[10, 20, 30, 40, 50, 60],
        None,
        None,
    );
    let (_, _, data) = decode(&png).expect("decode rgb8");
    assert_eq!(data, [10, 20, 30, 255, 40, 50, 60, 255]);
}

#[test]
fn gray8_with_trns_makes_the_key_sample_transparent() {
    let png = encode(
        3,
        1,
        ColorType::Grayscale,
        BitDepth::Eight,
        &[10, 20, 30],
        None,
        Some(&[0, 10]),
    );
    let (_, _, data) = decode(&png).expect("decode gray8 + trns");
    assert_eq!(data, [10, 10, 10, 0, 20, 20, 20, 255, 30, 30, 30, 255]);
}

#[test]
fn rgb8_with_trns_makes_the_key_color_transparent() {
    let png = encode(
        2,
        1,
        ColorType::Rgb,
        BitDepth::Eight,
        &[1, 2, 3, 1, 2, 4],
        None,
        Some(&[0, 1, 0, 2, 0, 3]),
    );
    let (_, _, data) = decode(&png).expect("decode rgb8 + trns");
    assert_eq!(data, [1, 2, 3, 0, 1, 2, 4, 255]);
}

#[test]
fn palette_with_trns_expands_to_rgba() {
    let palette = [255, 0, 0, 0, 0, 255];
    let png = encode(
        2,
        1,
        ColorType::Indexed,
        BitDepth::Eight,
        &[0, 1],
        Some(&palette),
        Some(&[200, 0]),
    );
    let (_, _, data) = decode(&png).expect("decode palette");
    assert_eq!(data, [255, 0, 0, 200, 0, 0, 255, 0]);
}

#[test]
fn one_bit_gray_expands_to_black_and_white() {
    let png = encode(
        8,
        1,
        ColorType::Grayscale,
        BitDepth::One,
        &[0b1010_0000],
        None,
        None,
    );
    let (_, _, data) = decode(&png).expect("decode gray1");
    let mut expected = Vec::new();
    for bit in [1, 0, 1, 0, 0, 0, 0, 0] {
        expected.extend_from_slice(&[bit * 255; 3]);
        expected.push(255);
    }
    assert_eq!(data, expected);
}

#[test]
fn sixteen_bit_rgb_keeps_the_high_bytes() {
    let png = encode(
        1,
        1,
        ColorType::Rgb,
        BitDepth::Sixteen,
        &[0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc],
        None,
        None,
    );
    let (_, _, data) = decode(&png).expect("decode rgb16");
    assert_eq!(data, [0x12, 0x56, 0x9a, 255]);
}

#[test]
fn truncated_and_foreign_inputs_are_rejected() {
    assert!(decode(&[]).is_err());
    assert!(decode(b"not a png").is_err());
    let png = encode(
        2,
        2,
        ColorType::Rgba,
        BitDepth::Eight,
        &rgba(&[[1; 4]; 4]),
        None,
        None,
    );
    assert!(decode(&png[..png.len() / 2]).is_err());
}

#[test]
fn decode_texture_reports_the_frame_size() {
    let png = encode(3, 2, ColorType::Rgb, BitDepth::Eight, &[0; 18], None, None);
    let texture = decode_texture(&png).expect("decode texture");
    assert_eq!((texture.width, texture.height), (3, 2));
    assert_eq!(texture.rgba.len(), 3 * 2 * 4);
}

#[test]
fn png_bytes_round_trips_through_decode() {
    let pixels = rgba(&[
        [255, 0, 0, 255],
        [0, 255, 0, 128],
        [0, 0, 255, 0],
        [1, 2, 3, 4],
    ]);
    let surface = Surface {
        width: 2,
        height: 2,
        rgba: pixels.clone(),
    };
    let png = png_bytes(&surface).expect("encode");
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(png.ends_with(b"IEND\xae\x42\x60\x82"));
    assert_eq!(decode(&png).expect("decode"), (2, 2, pixels));
}

#[test]
fn png_bytes_rejects_a_buffer_that_disagrees_with_the_surface_size() {
    let surface = Surface {
        width: 2,
        height: 2,
        rgba: vec![0; 12],
    };
    assert!(png_bytes(&surface).is_err());
}

#[test]
fn write_png_leaves_a_file_the_decoder_reads_back() {
    let surface = Surface {
        width: 3,
        height: 1,
        rgba: rgba(&[[9; 4]; 3]),
    };
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("write_png_test.png");
    write_png(&path, &surface).expect("write");
    let bytes = std::fs::read(&path).expect("read back");
    assert_eq!(decode(&bytes).expect("decode"), (3, 1, rgba(&[[9; 4]; 3])));
}
