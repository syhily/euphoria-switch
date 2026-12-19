use std::sync::Arc;

use yu_format::Codec;
use yu_gfx::CompositorFrame;
use yu_render::soft::Surface;
use yu_render::soft::TextureStore;
use yu_test_support::repo_str;
use yu_vfs::MemSource;

use crate::screen_crop::patch_frame;

pub(super) fn gpu_contract_alpha(mode: i64, src_alpha: u8, layer_alpha: i64) -> u8 {
    let layer8 = layer_alpha.clamp(0, 255) as f64;
    let a = if mode == 0 {
        let eff = if layer_alpha >= 256 {
            i32::from(src_alpha) + 1
        } else {
            ((i32::from(src_alpha) * layer8 as i32) >> 8 & 0xff) + 1
        };
        f64::from(eff) / 256.0
    } else {
        f64::from((f64::from(src_alpha) * layer8 / 255.0).round() as u8) / 255.0
    };
    let value = match mode {
        0 => 255.0 * (1.0 - a + a * a),
        2 => 255.0 * (1.0 - a),
        _ => 255.0,
    };
    value.round().clamp(0.0, 255.0) as u8
}

pub(super) fn check_blend_pixels_gpu_contract(mut render: impl FnMut(&CompositorFrame, &Surface) -> Arc<Surface>) {
    let alphas = [0u8, 85, 128, 255];
    let pixels = Surface {
        width: 4,
        height: 1,
        rgba: alphas.map(|a| [180, 90, 90, a]).concat(),
    };
    let bg = [60, 120, 180, 255];
    for (mode, expected) in [
        (0, [bg, [100, 110, 150, 255], [120, 105, 135, 255], [180, 90, 90, 255]]),
        (
            1,
            [bg, [120, 150, 210, 255], [150, 165, 225, 255], [240, 210, 255, 255]],
        ),
        (2, [bg, [46, 106, 159, 255], [39, 99, 148, 255], [18, 78, 116, 255]]),
        (
            5,
            [bg, [106, 136, 189, 255], [129, 144, 193, 255], [198, 168, 206, 255]],
        ),
    ] {
        let frame = patch_frame(4, 1, b"patch", mode, 256, yu_gfx::FilterMode::Point);
        let screen = render(&frame, &pixels);
        for (x, rgba) in expected.into_iter().enumerate() {
            let got = screen.pixel(x as u32, 0).expect("pixel");
            assert_eq!(&got[..3], &rgba[..3], "MODE={mode}, x={x}");
            let alpha = gpu_contract_alpha(mode, alphas[x], 256);
            assert!(
                got[3].abs_diff(alpha) <= 1,
                "MODE={mode}, x={x}: alpha {} vs contract {alpha}",
                got[3]
            );
        }
    }
    let opaque = Surface::new(1, 1, [180, 90, 90, 255]);
    for (mode, alpha, expected) in [
        (0, 0, bg),
        (0, 85, [100, 110, 150, 255]),
        (1, 85, [120, 150, 210, 255]),
        (2, 85, [46, 106, 159, 255]),
    ] {
        let frame = patch_frame(1, 1, b"patch", mode, alpha, yu_gfx::FilterMode::Point);
        let got = render(&frame, &opaque).pixel(0, 0).expect("pixel");
        assert_eq!(&got[..3], &expected[..3], "MODE={mode}, A={alpha}");
        let want = gpu_contract_alpha(mode, 255, alpha);
        assert!(
            got[3].abs_diff(want) <= 1,
            "MODE={mode}, A={alpha}: alpha {} vs contract {want}",
            got[3]
        );
    }
}

pub(super) fn png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = !0u32;
    for &byte in &out[start..] {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                0xedb8_8320 ^ (crc >> 1)
            } else {
                crc >> 1
            };
        }
    }
    out.extend_from_slice(&(!crc).to_be_bytes());
}

pub(super) fn png(width: u32, height: u32, rgba: &[u8], alpha: bool) -> Vec<u8> {
    let channels = if alpha { 4 } else { 3 };
    let mut raw = Vec::with_capacity((width as usize * channels + 1) * height as usize);
    for y in 0..height as usize {
        raw.push(0);
        for x in 0..width as usize {
            let i = (y * width as usize + x) * 4;
            raw.extend_from_slice(&rgba[i..i + 3]);
            if alpha {
                raw.push(rgba[i + 3]);
            }
        }
    }
    let mut zlib = vec![0x78, 0x01];
    let mut offset = 0;
    loop {
        let n = (raw.len() - offset).min(65535);
        let last = offset + n == raw.len();
        zlib.push(u8::from(last));
        zlib.extend_from_slice(&(n as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(n as u16)).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + n]);
        offset += n;
        if last {
            break;
        }
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in &raw {
        a = (a + u32::from(*byte)) % 65521;
        b = (b + a) % 65521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = width.to_be_bytes().to_vec();
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, if alpha { 6 } else { 2 }, 0, 0, 0]);
    png_chunk(&mut out, b"IHDR", &ihdr);
    png_chunk(&mut out, b"IDAT", &zlib);
    png_chunk(&mut out, b"IEND", &[]);
    out
}

pub(super) fn check_blend_pixels_soft(render: impl FnMut(&CompositorFrame, TextureStore, &Surface) -> Arc<Surface>) {
    check_blend_pixels_file(
        repo_str!("/reverse/evidence/cpu_blend_capture_game.tsv"),
        None,
        None,
        None,
        0,
        render,
    );
}

pub(super) fn check_blend_pixels_file(
    text: &str,
    only_mode: Option<i32>,
    only_flag7e: Option<bool>,
    min_width: Option<i32>,
    tolerance: i32,
    mut render: impl FnMut(&CompositorFrame, TextureStore, &Surface) -> Arc<Surface>,
) {
    let mut rows: Vec<Vec<i32>> = text
        .lines()
        .skip(1)
        .filter(|line| !line.is_empty())
        .map(|line| line.split('\t').map(|v| v.parse().unwrap()).collect())
        .filter(|row: &Vec<i32>| {
            only_mode.is_none_or(|mode| row[1] == mode)
                && only_flag7e.is_none_or(|flag| row[3] == i32::from(flag))
                && min_width.is_none_or(|width| row[0] >= width)
        })
        .collect();
    rows.sort_by_key(|row| (row[0], row[1], row[2], row[3]));
    let expected = rows.len();
    let mut checked = 0;
    let mut index = 0;
    while index < rows.len() {
        let head = &rows[index];
        let (width, mode, alpha, flag7e) = (head[0] as u32, head[1], head[2], head[3] == 1);
        let mut count = 0;
        while index + count < rows.len()
            && rows[index + count][0] == i32::try_from(width).unwrap()
            && rows[index + count][1..4] == rows[index][1..4]
        {
            count += 1;
        }
        let cell = &rows[index..index + count];
        index += count;
        let mut rgba = Vec::with_capacity(count * 4);
        for row in cell {
            rgba.extend_from_slice(&[row[9] as u8, row[10] as u8, row[11] as u8, row[12] as u8]);
        }
        let file = b"patch.png";
        let mut source = MemSource::new(Codec::Cp932);
        source.insert(file, png(width, 1, &rgba, flag7e)).expect("insert png");
        let mut store = TextureStore::new(Box::new(source), Codec::Cp932, Vec::new());
        store.resolve(file).expect("fixture png decodes");
        assert_eq!(store.has_alpha_channel(file), flag7e, "the 0.474 PNG decoder rule");
        let frame = patch_frame(
            width,
            1,
            file,
            i64::from(mode),
            i64::from(alpha),
            yu_gfx::FilterMode::Point,
        );
        let screen = render(&frame, store, &Surface::new(width, 1, [0, 0, 0, 0]));
        for row in cell {
            let x = row[4] as u32;
            let want = [row[13] as u8, row[14] as u8, row[15] as u8];
            let got = screen.pixel(x, 0).expect("pixel");
            for c in 0..3 {
                assert!(
                    (i32::from(got[c]) - i32::from(want[c])).abs() <= tolerance,
                    "MODE={mode} A={alpha} flag7e={flag7e} x={x} channel={c}: \
                        got={} want={want:?} tolerance={tolerance}",
                    got[c]
                );
            }
            checked += 1;
        }
    }
    assert_eq!(checked, expected);
}
