use yu_model::text::TextState;
use yu_model::text::TextStep;
use yu_model::text::flag;
use yu_test_support::evidence;

use crate::with_window;

#[test]
fn wrap_moves_to_next_line_before_drawing() {
    let mut t = with_window(70, 600);
    t.font.sx = 20;
    t.font.sy = 20;

    t.append_text(b"\x82\xa0\x82\xa0\x82\xa0");
    t.advance_reveal(
        0,
        yu_model::text::RevealInput {
            click: false,
            skip: false,
        },
    );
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

    assert_eq!(positions, [(0, 0), (8, 0), (0, 16)]);
}

#[test]
fn line_end_prohibition_wraps_before_open_bracket() {
    let mut t = with_window(44, 600);
    t.font.sx = 20;

    t.append_text(b"A\x81\x75");
    t.advance_reveal(
        0,
        yu_model::text::RevealInput {
            click: false,
            skip: false,
        },
    );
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

    t.advance_reveal(
        0,
        yu_model::text::RevealInput {
            click: false,
            skip: false,
        },
    );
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
    t.advance_reveal(
        0,
        yu_model::text::RevealInput {
            click: false,
            skip: false,
        },
    );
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
    t.advance_reveal(
        0,
        yu_model::text::RevealInput {
            click: false,
            skip: false,
        },
    );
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
    t.advance_reveal(
        1000,
        yu_model::text::RevealInput {
            click: false,
            skip: false,
        },
    );
    assert_eq!(t.reveal_flags, 0, "state+0x00==0: official returns immediately");
    assert_eq!(t.steps, [] as [yu_model::text::TextStep; 0]);
}

#[test]
fn manual_mode_does_not_advance_reveal() {
    let mut t = with_window(800, 600);
    t.set_output_mode(0);
    t.append_text(b"A");
    t.advance_reveal(
        1000,
        yu_model::text::RevealInput {
            click: false,
            skip: false,
        },
    );
    assert_eq!(t.reveal_flags, 0, "manual mode has no engine auto-advance");
}

#[test]
fn unknown_flag_stops_and_reports() {
    let mut t = with_window(800, 600);
    t.push_flag(b'X');
    assert_eq!(
        t.advance_reveal(
            0,
            yu_model::text::RevealInput {
                click: false,
                skip: false
            }
        ),
        Some(b'X')
    );
    assert_eq!(t.reveal_flags, 0);
}

#[test]
fn page_click_newline_and_full_page_match_0474_vectors() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::ints;

    let evidence = evidence!("text_state_vectors.flat.tsv");
    assert_eq!(ints(get(&evidence, "metrics.fixed_half")), vec![8, 20, 8, 20, 1]);
    assert_eq!(ints(get(&evidence, "metrics.fixed_full")), vec![16, 20, 16, 20, 2]);
    assert_eq!(ints(get(&evidence, "metrics.proportional_ink")), vec![6, 8, 6, 8, 3]);
    assert_eq!(ints(get(&evidence, "metrics.proportional_blank")), vec![4, 4, 4, 4, 4]);
    assert_eq!(int(get(&evidence, "metrics.textout_after_same_address_rewrite")), 6);

    let mut t = TextState::with_codec(yu_format::Codec::Cp932);
    t.set_window(Some((4, 4)));
    t.output_mode = 1;
    t.push_flag(flag::PAGE);
    t.push_flag(flag::END);
    assert_eq!(
        t.advance_reveal(
            0,
            yu_model::text::RevealInput {
                click: false,
                skip: true
            }
        ),
        None
    );
    assert_eq!(
        t.reveal_flags,
        int(get(&evidence, "page_clear.index")) as usize,
        "P and E consumed"
    );
    assert_eq!((t.cursor_x, t.cursor_y), (0, 0), "page clear resets the cursor");
    assert!(t.steps.iter().any(|s| matches!(s, TextStep::PageClear)));
    assert!(int(get(&evidence, "page_clear.dirty_calls")) > 0);

    let mut t = TextState::with_codec(yu_format::Codec::Cp932);
    t.set_window(Some((4, 4)));
    t.output_mode = 1;
    t.push_flag(flag::CLICK);
    t.push_flag(flag::END);
    assert_eq!(
        t.advance_reveal(
            0,
            yu_model::text::RevealInput {
                click: false,
                skip: false
            }
        ),
        None
    );
    assert_eq!(t.reveal_flags, int(get(&evidence, "click_wait.index")) as usize);
    assert!(t.click, "wait_flag");
    assert_eq!(int(get(&evidence, "click_wait.wait_flag")), 1);
    assert!(t.steps.is_empty(), "pixels unchanged");

    let mut t = TextState::with_codec(yu_format::Codec::Cp932);
    t.set_window(Some((4, 4)));
    t.output_mode = 1;
    t.apply_font_param("SY", 6);
    t.push_flag_sized(flag::RETURN);
    t.push_flag_sized(flag::END);
    assert_eq!(
        t.advance_reveal(
            0,
            yu_model::text::RevealInput {
                click: false,
                skip: true
            }
        ),
        None
    );
    assert_eq!(t.reveal_flags, int(get(&evidence, "newline.index")) as usize);
    assert_eq!(t.cursor_x, int(get(&evidence, "newline.x")));
    assert_eq!(t.cursor_y, int(get(&evidence, "newline.y")));

    let mut t = TextState::with_codec(yu_format::Codec::Cp932);
    t.set_window(Some((4, 10)));
    t.output_mode = 1;
    t.cursor_y = 8;
    t.append_text(b"A");
    t.push_flag(flag::HALF);
    t.push_flag(flag::END);
    assert_eq!(
        t.advance_reveal(
            0,
            yu_model::text::RevealInput {
                click: false,
                skip: true
            }
        ),
        None
    );
    assert!(t.steps.is_empty(), "pixels unchanged by the page-full prepass");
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
