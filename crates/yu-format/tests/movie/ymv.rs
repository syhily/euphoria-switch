use yu_format::code;
use yu_format::movie::ymv::DecryptedYmv;
use yu_format::movie::ymv::HEADER_BYTES;
use yu_format::movie::ymv::MAGIC;
use yu_format::movie::ymv::Ymv;
use yu_format::movie::ymv::YmvIndex;
use yu_format::movie::ymv::decrypt_in_place;

fn decoded_jpegs(ymv: &Ymv, index: u32) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
    let planes = ymv.frame_planes(index)?;
    let mut color = planes.color.to_vec();
    yu_format::movie::ymv::decrypt_in_place(&mut color);
    let alpha = planes.alpha.map(|plane| {
        let mut out = plane.to_vec();
        yu_format::movie::ymv::decrypt_in_place(&mut out);
        out
    });
    Some((color, alpha))
}

fn build(frames: u32, with_alpha: bool, w: u32, h: u32, fps: u32) -> Vec<u8> {
    let n = frames as usize;
    let mut color_planes: Vec<Vec<u8>> = Vec::new();
    let mut alpha_planes: Vec<Vec<u8>> = Vec::new();
    for i in 0..n {
        let mut c: Vec<u8> = (0..17)
            .map(|k| (i as u8).wrapping_mul(7).wrapping_add(k as u8))
            .collect();
        c[0] = 0xff;
        c[1] = 0xd8;
        decrypt_in_place(&mut c);
        color_planes.push(c);
        let mut a: Vec<u8> = (0..9).map(|k| (k as u8).wrapping_add(0x30)).collect();
        a[0] = 0xff;
        a[1] = 0xd8;
        decrypt_in_place(&mut a);
        alpha_planes.push(a);
    }
    let tables_end = HEADER_BYTES + n * 12;
    let mut out = Vec::new();
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&frames.to_le_bytes());
    out.extend_from_slice(&(u32::from(with_alpha)).to_le_bytes());
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.extend_from_slice(&fps.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    let mut off = tables_end;
    for c in &color_planes {
        out.extend_from_slice(&(off as u32).to_le_bytes());
        off += c.len() + alpha_planes[0].len();
    }
    for c in &color_planes {
        out.extend_from_slice(&(c.len() as u32).to_le_bytes());
    }
    for a in &alpha_planes {
        out.extend_from_slice(&(a.len() as u32).to_le_bytes());
    }
    for (c, a) in color_planes.iter().zip(alpha_planes.iter()) {
        out.extend_from_slice(c);
        out.extend_from_slice(a);
    }
    out
}

#[test]
fn parses_header_and_planes() {
    let bytes = build(3, true, 40, 30, 30);
    let header = Ymv::parse_header(&bytes[..HEADER_BYTES], b"pac/test.ymv").expect("header");
    let ymv = Ymv::parse(&bytes, b"pac/test.ymv").expect("parse");
    let info = ymv.info();
    assert_eq!(header, info);
    assert_eq!(info.version, 1);
    assert_eq!(info.frames, 3);
    assert_eq!((info.width, info.height, info.fps), (40, 30, 30));
    assert!(info.has_alpha);

    for i in 0..3u32 {
        let (color, alpha) = decoded_jpegs(&ymv, i).expect("frame");
        assert_eq!(&color[0..2], &[0xff, 0xd8]);
        assert_eq!(color.len(), 17);
        let alpha = alpha.expect("alpha");
        assert_eq!(&alpha[0..2], &[0xff, 0xd8]);
        assert_eq!(alpha.len(), 9);
    }
    assert!(ymv.frame_planes(3).is_none());
}

#[test]
fn indexed_and_owned_containers_match_full_parser() {
    let bytes = build(3, true, 40, 30, 30);
    let parsed = Ymv::parse(&bytes, b"test.ymv").unwrap();
    let index = YmvIndex::parse_tables(&bytes, bytes.len() as u64, b"test.ymv").unwrap();
    assert_eq!(index.info(), parsed.info());
    for frame in 0..3 {
        let span = index.frame_span(frame).unwrap();
        let full = parsed.frame_spans(frame).unwrap();
        assert_eq!((span.0 as usize, span.1, span.2), full);
    }

    let owned = DecryptedYmv::from_vec(bytes.clone(), b"test.ymv").unwrap();
    for frame in 0..3 {
        let (color, alpha) = owned.frame_planes(frame).unwrap();
        let expected = decoded_jpegs(&parsed, frame).unwrap();
        assert_eq!(color, expected.0);
        assert_eq!(alpha, expected.1.as_deref());
    }
}

#[test]
fn alpha_flag_zero_yields_no_second_plane() {
    let bytes = build(1, false, 1, 1, 24);
    let ymv = Ymv::parse(&bytes, b"x").expect("parse");
    assert!(!ymv.info().has_alpha);
    let frame = ymv.frame_planes(0).expect("frame");
    assert!(frame.alpha.is_none());
    assert!(decoded_jpegs(&ymv, 0).expect("jpegs").1.is_none());
}

#[test]
fn rejects_bad_magic_and_truncation() {
    let mut bytes = build(1, true, 1, 1, 24);
    bytes[0] = b'X';
    assert_eq!(Ymv::parse(&bytes, b"x").expect_err("magic").code, code::MAGIC);

    let bytes = build(1, true, 1, 1, 24);
    assert_eq!(Ymv::parse(&bytes[..10], b"x").expect_err("short").code, code::TRUNCATED);
    assert_eq!(
        Ymv::parse(&bytes[..HEADER_BYTES + 4], b"x")
            .expect_err("tables cut")
            .code,
        code::TRUNCATED
    );
}

#[test]
fn rejects_frame_span_outside_file() {
    let mut bytes = build(2, true, 1, 1, 24);

    let at = HEADER_BYTES + 2 * 4;
    bytes[at..at + 4].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
    assert_eq!(Ymv::parse(&bytes, b"x").expect_err("span").code, code::LIMIT);
}

#[test]
fn rejects_zero_frames() {
    let bytes = build(1, true, 1, 1, 24);
    let mut b = bytes;
    b[8..12].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(Ymv::parse(&b, b"x").expect_err("zero").code, code::COUNT);
}

#[test]
fn sdk_samples_parse() {
    let Ok(root) = std::env::var("YURIS_SAMPLE_SDK0495") else {
        if std::env::var("YURIS_REQUIRE_SAMPLES").ok().as_deref() == Some("1") {
            panic!("YURIS_REQUIRE_SAMPLES=1 but YURIS_SAMPLE_SDK0495 is not set");
        }
        return;
    };

    let dirs = [format!("{root}/data/pac"), format!("{root}/../data/pac")];
    let mut checked = 0usize;
    for dir in dirs {
        for (name, frames, w, h, fps) in [
            ("rain.ymv", 20u32, 800u32, 600u32, 24u32),
            ("sample2.ymv", 306, 400, 300, 30),
            ("sample3.ymv", 306, 400, 300, 30),
        ] {
            let path = format!("{dir}/{name}");
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let ymv = Ymv::parse(&bytes, path.as_bytes()).expect("parse sample");
            let info = ymv.info();
            assert_eq!(info.frames, frames, "{name}");
            assert_eq!((info.width, info.height, info.fps), (w, h, fps), "{name}");
            assert!(info.has_alpha, "{name}");
            let last = decoded_jpegs(&ymv, frames - 1).unwrap_or_else(|| panic!("{name} last frame decodes"));
            assert_eq!(&last.0[0..4], &[0xff, 0xd8, 0xff, 0xe0], "{name} color segment JPEG");
            let alpha = last.1.expect("alpha");
            assert_eq!(&alpha[0..4], &[0xff, 0xd8, 0xff, 0xe0], "{name} alpha segment JPEG");
            checked += 1;
        }
    }
    if checked == 0 && std::env::var("YURIS_REQUIRE_SAMPLES").ok().as_deref() == Some("1") {
        panic!("YURIS_REQUIRE_SAMPLES=1 but no data/pac/*.ymv under {root}");
    }
}
