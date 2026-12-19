use yu_model::text::TextState;
use yu_model::text::TextStep;
use yu_model::text::flag;

use crate::with_window;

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
    assert_eq!((t.cells[2].antialias, t.cells[2].gradation, t.cells[2].bold), (1, 3, 1));
}

#[test]
fn legacy_fold_preserves_undecodable_pairs_and_dangling_leads() {
    for codec in [yu_format::Codec::Cp932, yu_format::Codec::Gbk, yu_format::Codec::Big5] {
        let bytes = b"A\x82\x01\x82\x7f\x82";
        assert_eq!(TextState::fold_text_out_bytes(codec, bytes), bytes, "{codec:?}");
    }
}

#[test]
fn legacy_flags_and_delays_depend_on_leads_not_decodability() {
    let mut t = with_window(800, 600);
    t.wait_ms = 15;
    t.append_text(b"\x82\x01A\x82");
    assert_eq!(t.flags, b"212");
    assert_eq!(t.cells.iter().map(|cell| cell.delay).collect::<Vec<_>>(), [15, 7, 15]);
    t.advance_reveal(
        100,
        yu_model::text::RevealInput {
            click: false,
            skip: true,
        },
    );
    let glyphs: Vec<_> = t
        .steps
        .iter()
        .filter_map(|step| match step {
            TextStep::Glyph(glyph) => Some((glyph.bytes.as_slice(), glyph.full)),
            _ => None,
        })
        .collect();
    assert_eq!(glyphs, [(b"\x82\x01".as_slice(), true), (b"A".as_slice(), false)]);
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
    t.advance_reveal(
        1_000_000,
        yu_model::text::RevealInput {
            click: false,
            skip: true,
        },
    );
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
    t.advance_reveal(
        0,
        yu_model::text::RevealInput {
            click: false,
            skip: false,
        },
    );
    assert_eq!((t.reveal_bytes, t.reveal_flags), (4, 1));

    t.set_window(Some((800, 600)));
    t.advance_reveal(
        1000,
        yu_model::text::RevealInput {
            click: false,
            skip: false,
        },
    );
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
    t.advance_reveal(
        0,
        yu_model::text::RevealInput {
            click: false,
            skip: true,
        },
    );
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
    t.advance_reveal(
        0,
        yu_model::text::RevealInput {
            click: false,
            skip: false,
        },
    );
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
    assert_eq!(t.cursor_x, 7, "engine CLEAR does not reset the cursor at +0x14");
    assert_eq!(t.cursor_y, 9, "engine CLEAR does not reset the cursor at +0x18");
    assert!(t.click, "engine CLEAR does not reset the click state at +0x35");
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

    t.advance_reveal(
        0,
        yu_model::text::RevealInput {
            click: false,
            skip: false,
        },
    );
    assert_eq!((t.reveal_flags, t.reveal_bytes), (1, 1));
    t.advance_reveal(
        14,
        yu_model::text::RevealInput {
            click: false,
            skip: false,
        },
    );
    assert_eq!(t.reveal_bytes, 1, "full-width 15ms delay not reached");
    t.advance_reveal(
        15,
        yu_model::text::RevealInput {
            click: false,
            skip: false,
        },
    );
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

    t.advance_reveal(
        15,
        yu_model::text::RevealInput {
            click: true,
            skip: false,
        },
    );
    assert!(!t.click);
    assert!(
        !t.line_complete(),
        "a click consumes only 'C'; R/E stay for the next frame"
    );
    t.advance_reveal(
        15,
        yu_model::text::RevealInput {
            click: false,
            skip: false,
        },
    );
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
    t.advance_reveal(
        0,
        yu_model::text::RevealInput {
            click: false,
            skip: false,
        },
    );

    assert_eq!(t.steps, vec![TextStep::PageClear]);
    assert_eq!((t.cursor_x, t.cursor_y), (0, 0));
    assert_eq!(t.page_clear_seq, 1);
}
