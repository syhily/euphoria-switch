#![allow(clippy::unwrap_used)]

use yu_gfx::layer::LayerId;
use yu_gfx::text::TextDraw;
use yu_gfx::text::TextStyle;
use yu_test_support::evidence;

fn style() -> TextStyle {
    TextStyle {
        size_x: 12,
        size_y: 12,
        ..TextStyle::default()
    }
}

#[test]
fn outline_pass_order_matches_the_0474_blits() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;

    let evidence = evidence!("bno_command_vectors.flat.tsv");
    let recorded: Vec<(i32, i32)> = get(&evidence, "outline.coordinates")
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split("],[")
        .map(|pair| {
            let (x, y) = pair.split_once(',').expect("pair");
            (
                x.trim().parse::<u32>().unwrap() as i32,
                y.trim().parse::<u32>().unwrap() as i32,
            )
        })
        .collect();
    let d = TextDraw {
        target: LayerId::new(b"T"),
        bytes: vec![b'A'],
        codec: yu_format::Codec::Cp932,
        x: 0,
        y: 0,
        style: style(),
        set: 1,
        bno: None,
        image: None,
    };
    let (off, n) = d.composite_offsets();
    assert_eq!(n, 9);
    assert_eq!(&off[..9], &recorded[..], "x runs +1, 0, -1; y runs -1, 0, +1 inside it");
    assert_eq!(int(get(&evidence, "outline.blit_calls")), 9);
    assert_eq!(int(get(&evidence, "outline.changed_count")), 64);
    assert_eq!(
        get(&evidence, "default_drawmode0_full_cell.default_address").trim_matches('"'),
        "0x45c1cb"
    );
    assert_eq!(int(get(&evidence, "two_glyph_advance.advance")), 8);
    assert_eq!(int(get(&evidence, "two_glyph_advance.blit_calls")), 2);
}

#[test]
fn bno_command_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;

    let sdk = evidence!("bno_command_vectors.flat.tsv");
    let game = evidence!("bno_command_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("bno_command_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "6");
    assert_eq!(get(&diff, "twins.raster"), "\"0x43e1a4\"");
}

#[test]
fn composite_passes_follow_rea_branches() {
    let mut d = TextDraw {
        target: LayerId::new(b"T"),
        bytes: vec![b'A'],
        codec: yu_format::Codec::Cp932,
        x: 0,
        y: 0,
        style: style(),
        set: 0,
        bno: None,
        image: None,
    };

    assert_eq!(d.composite_passes(), 1);
    let (off, n) = d.composite_offsets();
    assert_eq!((n, off[0]), (1, (0, 0)));

    d.set = 1;
    assert_eq!(d.composite_passes(), 9);
    let (off, n) = d.composite_offsets();
    assert_eq!(n, 9);
    assert!(off[..9].contains(&(-1, -1)));
    assert!(off[..9].contains(&(0, 0)));
    assert!(off[..9].contains(&(1, 1)));

    d.set = 10;
    assert_eq!(d.composite_passes(), 9);
    let (off, _) = d.composite_offsets();
    assert!(off[..9].contains(&(-10, 10)));

    d.set = 11;
    assert_eq!(d.composite_passes(), 3);
    let (off, n) = d.composite_offsets();
    assert_eq!(n, 3);
    assert_eq!((off[0], off[1], off[2]), ((1, 0), (0, 1), (1, 1)));
}
