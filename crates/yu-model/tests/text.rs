use yu_model::text::*;
use yu_test_support::evidence;

fn with_window(w: i64, h: i64) -> TextState {
    let mut t = TextState::default();
    t.set_window(Some((w, h)));
    t
}

#[test]
fn append_text_flags_and_cells_match_cp932() {
    let mut t = TextState::default();
    t.font.sx = 24;
    t.font.sy = 30;
    t.font.color = 0x11_2233;
    t.font.color2 = 0x44_5566;
    t.font.antialias = 1;
    t.font.gradation = 3;
    t.font.bold = 1;
    t.wait_ms = 15;

    t.append_text(b"A\x82\xB1B");
    assert_eq!(t.bytes, b"A\x82\xB1B");
    assert_eq!(t.flags, vec![flag::HALF, flag::FULL, flag::HALF]);
    assert_eq!(t.cells.len(), 3);
    assert_eq!(t.cells[0].width, 24);
    assert_eq!(t.cells[0].height, 30);
    assert_eq!(t.cells[0].delay, 7, "half-width WAIT/2");
    assert_eq!(t.cells[1].delay, 15, "full-width WAIT");
    assert_eq!(t.cells[2].fg, 0x11_2233);
    assert_eq!(t.cells[2].bg, 0x44_5566);
    assert_eq!(
        (t.cells[2].antialias, t.cells[2].gradation, t.cells[2].bold),
        (1, 3, 1)
    );
}

#[test]
fn legacy_fold_preserves_undecodable_pairs_and_dangling_leads() {
    for codec in [
        yu_format::Codec::Cp932,
        yu_format::Codec::Gbk,
        yu_format::Codec::Big5,
    ] {
        let bytes = b"A\x82\x01\x82\x7f\x82";
        assert_eq!(
            TextState::fold_text_out_bytes(codec, bytes),
            bytes,
            "{codec:?}"
        );
    }
}

#[test]
fn legacy_flags_and_delays_depend_on_leads_not_decodability() {
    let mut t = with_window(800, 600);
    t.wait_ms = 15;
    t.append_text(b"\x82\x01A\x82");
    assert_eq!(t.flags, b"212");
    assert_eq!(
        t.cells.iter().map(|cell| cell.delay).collect::<Vec<_>>(),
        [15, 7, 15]
    );
    t.advance_reveal(100, false, true);
    let glyphs: Vec<_> = t
        .steps
        .iter()
        .filter_map(|step| match step {
            TextStep::Glyph(glyph) => Some((glyph.bytes.as_slice(), glyph.full)),
            _ => None,
        })
        .collect();
    assert_eq!(
        glyphs,
        [(b"\x82\x01".as_slice(), true), (b"A".as_slice(), false)]
    );
    assert_eq!(
        (t.reveal_bytes, t.reveal_flags),
        (3, 2),
        "an isolated FULL has no two bytes to draw"
    );
}

#[test]
fn long_ascii_text_draws_every_byte() {
    let mut t = with_window(800, 600);
    t.wait_ms = 15;
    let text = "Los textos de prueba recorren la ventana completa sin perder ningun byte: \
                    cada palabra, coma y punto debe aparecer una sola vez en el flujo de dibujo, \
                    incluso cuando la linea supera el ancho visible y el motor la divide en \
                    varios tramos consecutivos.";
    t.append_text(text.as_bytes());
    t.advance_reveal(1_000_000, false, true);
    let drawn: Vec<u8> = t
        .steps
        .iter()
        .filter_map(|step| match step {
            TextStep::Glyph(glyph) => Some(glyph.bytes.as_slice()),
            _ => None,
        })
        .flatten()
        .copied()
        .collect();
    assert_eq!(String::from_utf8_lossy(&drawn), text);
}

#[test]
fn legacy_draw_keeps_flag_width_after_pair_cursor_asymmetry() {
    let mut t = with_window(45, 600);
    t.font.sx = 11;
    t.wait_ms = 15;
    t.append_text(b"\x81\x49\x81\x48\x82\xa0AB\x82\xa0C");
    t.advance_reveal(0, false, false);
    assert_eq!((t.reveal_bytes, t.reveal_flags), (4, 1));

    t.set_window(Some((800, 600)));
    t.advance_reveal(1000, false, false);
    let glyphs: Vec<_> = t
        .steps
        .iter()
        .filter_map(|step| match step {
            TextStep::Glyph(glyph) => Some((glyph.bytes.as_slice(), glyph.full)),
            _ => None,
        })
        .collect();
    assert_eq!(
        glyphs,
        [
            (b"\x81\x49".as_slice(), true),
            (b"\x81\x48".as_slice(), true),
            (b"\x82\xa0".as_slice(), true),
            (b"AB".as_slice(), true),
            (b"\x82".as_slice(), false),
            (b"\xa0".as_slice(), false),
        ]
    );
    assert_eq!((t.reveal_bytes, t.reveal_flags), (10, 5));
}

#[test]
fn utf8_fold_append_and_draw_keep_two_three_four_byte_characters() {
    let text = "Aé終😀B";
    let bytes = TextState::fold_text_out_bytes(yu_format::Codec::Utf8, text.as_bytes());
    assert_eq!(bytes, text.as_bytes());
    let mut t = TextState::with_codec(yu_format::Codec::Utf8);
    t.set_window(Some((800, 600)));
    t.wait_ms = 15;
    t.append_text(&bytes);
    assert_eq!(t.flags, b"12221");
    assert_eq!(
        t.cells.iter().map(|cell| cell.delay).collect::<Vec<_>>(),
        [7, 15, 15, 15, 7]
    );
    t.advance_reveal(0, false, true);
    let glyphs: Vec<_> = t
        .steps
        .iter()
        .filter_map(|step| match step {
            TextStep::Glyph(glyph) => Some((glyph.bytes.as_slice(), glyph.full, glyph.x)),
            _ => None,
        })
        .collect();
    assert_eq!(
        glyphs,
        [
            (b"A".as_slice(), false, 0),
            ("é".as_bytes(), true, 10),
            ("終".as_bytes(), true, 30),
            ("😀".as_bytes(), true, 50),
            (b"B".as_slice(), false, 70),
        ]
    );
    assert_eq!((t.reveal_bytes, t.reveal_flags), (bytes.len(), 5));
}

#[test]
fn utf8_ascii_keeps_existing_wrap_behavior() {
    let mut t = TextState::with_codec(yu_format::Codec::Utf8);
    t.set_window(Some((44, 600)));
    t.font.sx = 16;
    t.font.sy = 16;
    t.append_text(b"ABCDE");
    t.advance_reveal(0, false, false);
    let positions: Vec<_> = t
        .steps
        .iter()
        .filter_map(|step| match step {
            TextStep::Glyph(glyph) => Some((glyph.x, glyph.y)),
            _ => None,
        })
        .collect();
    assert_eq!(positions, [(0, 0), (8, 0), (16, 0), (24, 0), (0, 16)]);
}

#[test]
fn control_flags_and_clear_keep_cursor_and_surface() {
    let mut t = TextState::default();
    t.push_flag_sized(flag::RETURN);
    t.push_flag(flag::END);
    assert_eq!(t.flags, vec![b'R', b'E']);
    assert_eq!(t.cells[0].height, 20, "RETURN with SX/SY");
    assert_eq!(t.cells[1].height, 0, "E does not write width/height");
    t.cursor_x = 7;
    t.cursor_y = 9;
    t.click = true;
    t.steps.push(TextStep::PageClear);
    t.clear();
    assert!(t.flags.is_empty() && t.bytes.is_empty());
    assert_eq!(
        t.cursor_x, 7,
        "engine CLEAR does not reset the cursor at +0x14"
    );
    assert_eq!(
        t.cursor_y, 9,
        "engine CLEAR does not reset the cursor at +0x18"
    );
    assert!(
        t.click,
        "engine CLEAR does not reset the click state at +0x35"
    );
    assert_eq!(t.steps.len(), 1, "CLEAR does not clear committed glyphs");
}

#[test]
fn output_mode_is_low_byte() {
    let mut t = TextState::default();
    t.set_output_mode(1);
    assert_eq!(t.output_mode, 1);
    t.set_output_mode(0);
    assert_eq!(t.output_mode, 0);
    t.set_output_mode(-1);
    assert_eq!(t.output_mode, 0xff);
}

#[test]
fn default_buttons_match_manual_assignments() {
    let t = TextState::default();
    assert_eq!(t.click_buttons, [1, 13, 0x3ff, 0x3ff]);
    assert_eq!(t.skip_buttons, [17, 0x3ff, 0x3ff, 0x3ff]);
}

#[test]
fn reveal_uses_full_half_delays_and_click_stops() {
    let mut t = with_window(800, 600);
    t.wait_ms = 15;
    t.append_text(b"A\x82\xa0");

    t.push_flag(flag::CLICK);
    t.push_flag_sized(flag::RETURN);
    t.push_flag(flag::END);
    assert_eq!(t.cells[0].delay, 7);
    assert_eq!(t.cells[1].delay, 15);

    t.advance_reveal(0, false, false);
    assert_eq!((t.reveal_flags, t.reveal_bytes), (1, 1));
    t.advance_reveal(14, false, false);
    assert_eq!(t.reveal_bytes, 1, "full-width 15ms delay not reached");
    t.advance_reveal(15, false, false);
    assert_eq!((t.reveal_flags, t.reveal_bytes), (2, 3));
    assert!(t.click, "on 'C' set click-wait and stop");
    assert_eq!(t.steps.len(), 2);
    match &t.steps[0] {
        TextStep::Glyph(g) => assert_eq!((g.x, g.y, g.full), (0, 0, false)),
        other => panic!("first step = {other:?}"),
    }
    match &t.steps[1] {
        TextStep::Glyph(g) => assert_eq!((g.x, g.y, g.full), (10, 0, true)),
        other => panic!("second step = {other:?}"),
    }
    assert_eq!(t.cursor_x, 30);

    t.advance_reveal(15, true, false);
    assert!(!t.click);
    assert!(
        !t.line_complete(),
        "a click consumes only 'C'; R/E stay for the next frame"
    );
    t.advance_reveal(15, false, false);
    assert_eq!(t.cursor_x, 0);
    assert_eq!(t.cursor_y, 20, "R uses that flag's line height (SY=20)");
    assert!(t.line_complete());
    assert!(t.clear_pending);
}

#[test]
fn p_clears_cursor_and_pushes_page_clear() {
    let mut t = with_window(800, 600);
    t.append_text(b"AB");
    t.push_flag_sized(flag::PAGE);
    t.advance_reveal(0, false, false);

    assert_eq!(t.steps, vec![TextStep::PageClear]);
    assert_eq!((t.cursor_x, t.cursor_y), (0, 0));
    assert_eq!(t.page_clear_seq, 1);
}

#[test]
fn wrap_moves_to_next_line_before_drawing() {
    let mut t = with_window(70, 600);
    t.font.sx = 20;
    t.font.sy = 20;

    t.append_text(b"\x82\xa0\x82\xa0\x82\xa0");
    t.advance_reveal(0, false, false);
    let pos: Vec<(i64, i64)> = t
        .steps
        .iter()
        .filter_map(|s| match s {
            TextStep::Glyph(g) => Some((g.x, g.y)),
            _ => None,
        })
        .collect();

    assert_eq!(pos, vec![(0, 0), (20, 0), (0, 20)]);
}

#[test]
fn legacy_half_width_advances_half_but_wraps_at_full_sx() {
    let mut t = with_window(44, 600);
    t.font.sx = 16;
    t.font.sy = 16;
    t.append_text(b"ABC");
    t.advance_reveal(0, false, false);
    let positions: Vec<_> = t
        .steps
        .iter()
        .filter_map(|step| match step {
            TextStep::Glyph(glyph) => Some((glyph.x, glyph.y)),
            _ => None,
        })
        .collect();

    assert_eq!(positions, [(0, 0), (8, 0), (0, 16)]);
}

#[test]
fn line_end_prohibition_wraps_before_open_bracket() {
    let mut t = with_window(44, 600);
    t.font.sx = 20;

    t.append_text(b"A\x81\x75");
    t.advance_reveal(0, false, false);
    let glyphs: Vec<(i64, i64)> = t
        .steps
        .iter()
        .filter_map(|s| match s {
            TextStep::Glyph(g) => Some((g.x, g.y)),
            _ => None,
        })
        .collect();

    assert_eq!(glyphs, vec![(0, 0), (0, 20)]);
}

#[test]
fn hanging_punctuation_stays_on_line() {
    let mut t = with_window(45, 600);
    t.font.sx = 20;
    t.append_text(b"A\x81\x42");

    t.advance_reveal(0, false, false);
    let glyphs: Vec<(i64, i64)> = t
        .steps
        .iter()
        .filter_map(|s| match s {
            TextStep::Glyph(g) => Some((g.x, g.y)),
            _ => None,
        })
        .collect();

    assert_eq!(glyphs, vec![(0, 0), (10, 0)]);
}

#[test]
fn pair_kinsoku_draws_two_glyphs_with_one_flag() {
    let mut t = with_window(45, 600);
    t.font.sx = 11;
    t.wait_ms = 15;

    t.append_text(b"\x81\x49\x81\x48\x82\xa0");
    t.advance_reveal(0, false, false);
    let glyphs: Vec<(i64, i64)> = t
        .steps
        .iter()
        .filter_map(|s| match s {
            TextStep::Glyph(g) => Some((g.x, g.y)),
            _ => None,
        })
        .collect();

    assert_eq!(glyphs, vec![(0, 0), (11, 0)]);

    assert_eq!((t.reveal_bytes, t.reveal_flags), (4, 1));
}

#[test]
fn switching_surface_epoch_clears_journal_but_not_buffer() {
    let mut t = with_window(800, 600);
    t.append_text(b"A");
    t.advance_reveal(0, false, false);
    assert_eq!(t.steps.len(), 1);
    let seq = t.page_clear_seq;
    t.reset_surface_epoch();
    assert_eq!(t.steps.len(), 0, "a new layer starts from an empty surface");
    assert_eq!(t.page_clear_seq, seq.wrapping_add(1));
    assert_eq!(
        t.bytes, b"A",
        "the pending display buffer is not cleared (official only swaps state+0x00)"
    );
}

#[test]
fn no_target_layer_does_not_advance() {
    let mut t = TextState::default();
    t.append_text(b"A");
    t.push_flag(flag::END);
    t.advance_reveal(1000, false, false);
    assert_eq!(
        t.reveal_flags, 0,
        "state+0x00==0: official returns immediately"
    );
    assert!(t.steps.is_empty());
}

#[test]
fn manual_mode_does_not_advance_reveal() {
    let mut t = with_window(800, 600);
    t.set_output_mode(0);
    t.append_text(b"A");
    t.advance_reveal(1000, false, false);
    assert_eq!(t.reveal_flags, 0, "manual mode has no engine auto-advance");
}

#[test]
fn unknown_flag_stops_and_reports() {
    let mut t = with_window(800, 600);
    t.push_flag(b'X');
    assert_eq!(t.advance_reveal(0, false, false), Some(b'X'));
    assert_eq!(t.reveal_flags, 0);
}

#[test]
fn page_click_newline_and_full_page_match_0474_vectors() {
    use yu_test_support::evidence::{get, int, ints};
    let evidence = evidence!("text_state_vectors.flat.tsv");
    assert_eq!(
        ints(get(&evidence, "metrics.fixed_half")),
        vec![8, 20, 8, 20, 1]
    );
    assert_eq!(
        ints(get(&evidence, "metrics.fixed_full")),
        vec![16, 20, 16, 20, 2]
    );
    assert_eq!(
        ints(get(&evidence, "metrics.proportional_ink")),
        vec![6, 8, 6, 8, 3]
    );
    assert_eq!(
        ints(get(&evidence, "metrics.proportional_blank")),
        vec![4, 4, 4, 4, 4]
    );
    assert_eq!(
        int(get(&evidence, "metrics.textout_after_same_address_rewrite")),
        6
    );

    let mut t = TextState::with_codec(yu_format::Codec::Cp932);
    t.set_window(Some((4, 4)));
    t.output_mode = 1;
    t.push_flag(flag::PAGE);
    t.push_flag(flag::END);
    assert_eq!(t.advance_reveal(0, false, true), None);
    assert_eq!(
        t.reveal_flags,
        int(get(&evidence, "page_clear.index")) as usize,
        "P and E consumed"
    );
    assert_eq!(
        (t.cursor_x, t.cursor_y),
        (0, 0),
        "page clear resets the cursor"
    );
    assert!(t.steps.iter().any(|s| matches!(s, TextStep::PageClear)));
    assert!(int(get(&evidence, "page_clear.dirty_calls")) > 0);

    let mut t = TextState::with_codec(yu_format::Codec::Cp932);
    t.set_window(Some((4, 4)));
    t.output_mode = 1;
    t.push_flag(flag::CLICK);
    t.push_flag(flag::END);
    assert_eq!(t.advance_reveal(0, false, false), None);
    assert_eq!(
        t.reveal_flags,
        int(get(&evidence, "click_wait.index")) as usize
    );
    assert!(t.click, "wait_flag");
    assert_eq!(int(get(&evidence, "click_wait.wait_flag")), 1);
    assert!(t.steps.is_empty(), "pixels unchanged");

    let mut t = TextState::with_codec(yu_format::Codec::Cp932);
    t.set_window(Some((4, 4)));
    t.output_mode = 1;
    t.apply_font_param("SY", 6);
    t.push_flag_sized(flag::RETURN);
    t.push_flag_sized(flag::END);
    assert_eq!(t.advance_reveal(0, false, true), None);
    assert_eq!(
        t.reveal_flags,
        int(get(&evidence, "newline.index")) as usize
    );
    assert_eq!(t.cursor_x, int(get(&evidence, "newline.x")));
    assert_eq!(t.cursor_y, int(get(&evidence, "newline.y")));

    let mut t = TextState::with_codec(yu_format::Codec::Cp932);
    t.set_window(Some((4, 10)));
    t.output_mode = 1;
    t.cursor_y = 8;
    t.append_text(b"A");
    t.push_flag(flag::HALF);
    t.push_flag(flag::END);
    assert_eq!(t.advance_reveal(0, false, true), None);
    assert!(
        t.steps.is_empty(),
        "pixels unchanged by the page-full prepass"
    );
    assert_eq!(
        get(&evidence, "page_full_prepass.return").trim_matches('"'),
        "0xffffffff"
    );
    assert_eq!(get(&evidence, "page_full_prepass.pixels_unchanged"), "true");
}

#[test]
fn text_state_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("text_state_vectors.flat.tsv");
    let game = evidence!("text_state_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("text_state_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "6");
    assert_eq!(get(&diff, "twins.raster"), "\"0x43e1a4\"");
    assert_eq!(get(&diff, "twins.text_step_entry"), "\"0x404860\"");
}

#[test]
fn text_out_fold_and_limits_match_0474_vectors() {
    use yu_format::Codec;
    use yu_model::value::Value;
    use yu_test_support::evidence::get;
    let evidence = evidence!("p0_dialog_underscore_vectors.flat.tsv");
    let hex_bytes = |path: &str| -> Vec<u8> {
        let text = get(&evidence, path).trim_matches('"');
        assert!(text.len() % 2 == 0);
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    };
    let input = hex_bytes("underscore_text_out.str_folding.in_hex");
    let output = hex_bytes("underscore_text_out.str_folding.out_hex");
    assert_eq!(input.len(), 7, "A, TAB, 0x7F, 0xB1, あ (CP932 pair), Z");
    assert_eq!(
        TextState::fold_text_out_bytes(Codec::Cp932, &input),
        output,
        "control bytes fold to space, lead pairs and 0x20/0x7E stay"
    );
    assert_eq!(
        get(&evidence, "underscore_text_out.str_folding.flags").trim_matches('"'),
        "111121"
    );
    let pitches: Vec<i64> = get(&evidence, "underscore_text_out.str_folding.pitches")
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(|v| v.trim().parse().unwrap())
        .collect();
    assert_eq!(
        pitches,
        vec![12, 12, 12, 12, 24, 12],
        "the CP932 pair advances 24"
    );
    assert_eq!(
        Value::Int(-123456789012).cast_to_str().unwrap(),
        Value::Str(
            get(&evidence, "underscore_text_out.int_neg64.bytes")
                .trim_matches('"')
                .as_bytes()
                .to_vec()
        )
    );
    for key in ["float_3_5", "float_neg_0_125"] {
        let text = get(&evidence, &format!("underscore_text_out.{key}")).trim_matches('"');
        let value: f64 = text.parse().unwrap();
        assert_eq!(
            Value::Float(value).cast_to_str().unwrap(),
            Value::Str(text.as_bytes().to_vec()),
            "{key}"
        );
    }
    assert_eq!(get(&evidence, "underscore_text_out.len_0x400_ok"), "true");
    assert_eq!(
        get(&evidence, "underscore_text_out.len_0x401_err").trim(),
        "[\"0xffffffff\",\"0x18e8e\"]"
    );
    assert_eq!(
        get(&evidence, "underscore_text_out.total_0x1ffd_ok"),
        "true"
    );
    assert_eq!(
        get(&evidence, "underscore_text_out.total_0x1ffe_err").trim(),
        "[\"0xffffffff\",\"0x18e70\"]"
    );
    assert_eq!(
        TextState::fold_text_out_bytes(Codec::Big5, &[0xa1, 0x41]),
        vec![0xa1, 0x41]
    );
}
