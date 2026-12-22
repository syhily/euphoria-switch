#![allow(clippy::unwrap_used)]

fn parse_u32_const(src: &str, name: &str) -> u32 {
    for line in src.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("pub const ")
            && let Some((lhs, rhs)) = rest.split_once(':')
            && lhs.trim() == name
            && let Some(value) = rhs.split_once('=').map(|(_, v)| v.trim().trim_end_matches(';'))
        {
            return value.parse::<u32>().unwrap();
        }
    }
    panic!("constant {name} missing from generated metadata");
}

fn parse_f32_const(src: &str, name: &str) -> f32 {
    for line in src.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("pub const ")
            && let Some((lhs, rhs)) = rest.split_once(':')
            && lhs.trim() == name
            && let Some(value) = rhs.split_once('=').map(|(_, v)| v.trim().trim_end_matches(';'))
        {
            return value.parse::<f32>().unwrap();
        }
    }
    panic!("constant {name} missing from generated metadata");
}

#[test]
fn baked_cursor_buffers_match_emitted_metadata_and_are_row_padded() {
    let out_dir = std::path::PathBuf::from(env!("OUT_DIR"));
    let meta = std::fs::read_to_string(out_dir.join("pointer_meta.rs")).unwrap();

    let arrow_w = parse_u32_const(&meta, "ARROW_SRC_W");
    let arrow_h = parse_u32_const(&meta, "ARROW_SRC_H");
    let arrow_row = parse_u32_const(&meta, "ARROW_ROW_BYTES");
    assert_eq!((arrow_w, arrow_h), (46, 48));
    assert_eq!(arrow_row, (arrow_w * 4 + 255) & !255);
    assert_eq!(arrow_row % 256, 0);

    assert_eq!(euphoria_switch::cursor_baked::ARROW_ROW_BYTES, arrow_row);
    assert_eq!(euphoria_switch::cursor_baked::ARROW_SRC_W, arrow_w);
    assert_eq!(euphoria_switch::cursor_baked::ARROW_SRC_H, arrow_h);

    let arrow = std::fs::read(out_dir.join("arrow.rgba")).unwrap();
    assert_eq!(arrow.len(), (arrow_row * arrow_h) as usize);
    for y in 0..arrow_h as usize {
        let row = &arrow[y * arrow_row as usize..(y + 1) * arrow_row as usize];
        assert!(row[(arrow_w * 4) as usize..].iter().all(|&b| b == 0));
    }

    let hand_w = parse_u32_const(&meta, "HAND_SRC_W");
    let hand_h = parse_u32_const(&meta, "HAND_SRC_H");
    let hand_row = parse_u32_const(&meta, "HAND_ROW_BYTES");
    assert_eq!(euphoria_switch::cursor_baked::HAND_ROW_BYTES, hand_row);
    assert_eq!(hand_row, (hand_w * 4 + 255) & !255);
    let hand = std::fs::read(out_dir.join("hand.rgba")).unwrap();
    assert_eq!(hand.len(), (hand_row * hand_h) as usize);
}

#[test]
fn baked_hotspots_and_dimensions_match_host_constants() {
    let out_dir = std::path::PathBuf::from(env!("OUT_DIR"));
    let meta = std::fs::read_to_string(out_dir.join("pointer_meta.rs")).unwrap();

    assert_eq!(parse_f32_const(&meta, "ARROW_HOTSPOT_X"), yu_host::ARROW_HOTSPOT_X);
    assert_eq!(parse_f32_const(&meta, "ARROW_HOTSPOT_Y"), yu_host::ARROW_HOTSPOT_Y);
    assert_eq!(parse_f32_const(&meta, "HAND_HOTSPOT_X"), yu_host::HAND_HOTSPOT_X);
    assert_eq!(parse_f32_const(&meta, "HAND_HOTSPOT_Y"), yu_host::HAND_HOTSPOT_Y);

    assert_eq!(parse_u32_const(&meta, "ARROW_SRC_W") as u32, yu_host::ARROW_SRC_W);
    assert_eq!(parse_u32_const(&meta, "ARROW_SRC_H") as u32, yu_host::ARROW_SRC_H);
    assert_eq!(parse_u32_const(&meta, "HAND_SRC_W") as u32, yu_host::HAND_SRC_W);
    assert_eq!(parse_u32_const(&meta, "HAND_SRC_H") as u32, yu_host::HAND_SRC_H);
}

#[test]
fn embedded_host_fonts_are_valid_non_empty_sfnt_faces() {
    let fonts = euphoria_switch::host_fonts();
    assert_eq!(fonts.len(), 3);
    for font in &fonts {
        assert!(font.len() > 10_000_000);
        assert_eq!(&font[..4], &[0x00, 0x01, 0x00, 0x00]);
    }
}

#[test]
fn opposans_is_first_embedded_font_and_preferred_default() {
    use yu_engine::engine::FontChoice;
    use yu_engine::engine::preferred_host_font_choice;

    let fonts = euphoria_switch::host_fonts();
    assert_eq!(
        &fonts[0][..],
        include_bytes!("../../localization/fonts/OPPOSans.ttf").as_slice()
    );
    assert_eq!(preferred_host_font_choice(&fonts), FontChoice::HostFont(0));
}

#[test]
fn padded_cursor_rows_unpack_back_to_exact_tight_pixels() {
    let out_dir = std::path::PathBuf::from(env!("OUT_DIR"));
    let meta = std::fs::read_to_string(out_dir.join("pointer_meta.rs")).unwrap();
    for (prefix, tight_w, tight_h) in [
        (
            "ARROW",
            parse_u32_const(&meta, "ARROW_SRC_W"),
            parse_u32_const(&meta, "ARROW_SRC_H"),
        ),
        (
            "HAND",
            parse_u32_const(&meta, "HAND_SRC_W"),
            parse_u32_const(&meta, "HAND_SRC_H"),
        ),
    ] {
        let row_bytes = parse_u32_const(&meta, &format!("{prefix}_ROW_BYTES"));
        let bytes = std::fs::read(out_dir.join(format!("{}.rgba", prefix.to_ascii_lowercase()))).unwrap();
        assert_eq!(row_bytes % 4, 0, "{prefix} stride must be texel-aligned");
        assert_eq!(row_bytes % 256, 0, "{prefix} stride must be 256-byte aligned");
        let tight_row = (tight_w * 4) as usize;
        let mut unpacked = Vec::with_capacity(tight_row * tight_h as usize);
        for y in 0..tight_h as usize {
            let start = y * row_bytes as usize;
            let row = &bytes[start..start + row_bytes as usize];
            unpacked.extend_from_slice(&row[..tight_row]);
            assert!(row[tight_row..].iter().all(|&b| b == 0));
        }
        assert_eq!(unpacked.len(), tight_row * tight_h as usize);
        assert!(
            unpacked.iter().any(|&b| b != 0),
            "{prefix} pixels must contain non-zero image data"
        );
    }
}

#[test]
fn cursor_upload_bounds_pure_function_accepts_baked_strides_and_rejects_tight_stride_for_arrow() {
    use euphoria_switch::cursor_baked::ARROW_ROW_BYTES;
    use euphoria_switch::cursor_baked::ARROW_SRC_H;
    use euphoria_switch::cursor_baked::ARROW_SRC_W;
    use euphoria_switch::cursor_baked::HAND_ROW_BYTES;
    use euphoria_switch::cursor_baked::HAND_SRC_H;
    use euphoria_switch::cursor_baked::HAND_SRC_W;
    use euphoria_switch::cursor_overlay::cursor_upload_rows_in_bounds;

    assert!(cursor_upload_rows_in_bounds(
        (ARROW_ROW_BYTES * ARROW_SRC_H) as usize,
        ARROW_ROW_BYTES,
        ARROW_SRC_W,
        ARROW_SRC_H
    ));
    assert_eq!(ARROW_ROW_BYTES, 256);
    assert_ne!(ARROW_ROW_BYTES, ARROW_SRC_W * 4);
    assert!(cursor_upload_rows_in_bounds(
        (HAND_ROW_BYTES * HAND_SRC_H) as usize,
        HAND_ROW_BYTES,
        HAND_SRC_W,
        HAND_SRC_H
    ));
    assert!(!cursor_upload_rows_in_bounds(100, 0, ARROW_SRC_W, ARROW_SRC_H));
    assert!(!cursor_upload_rows_in_bounds(100_000, ARROW_ROW_BYTES, 0, ARROW_SRC_H));
    assert!(!cursor_upload_rows_in_bounds(100_000, ARROW_ROW_BYTES, ARROW_SRC_W, 0));
    assert!(!cursor_upload_rows_in_bounds(
        (ARROW_ROW_BYTES * ARROW_SRC_H) as usize - 1,
        ARROW_ROW_BYTES,
        ARROW_SRC_W,
        ARROW_SRC_H
    ));
}
