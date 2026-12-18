use yu_gfx::surface::glyph::*;
use yu_gfx::surface::Texture;
use yu_gfx::TextImage;
use yu_test_support::evidence;
#[test]
fn text_cell_paint_matches_the_0474_blits() {
    use yu_test_support::evidence::{get, int, nested_u8};
    let evidence = evidence!("bno_command_vectors.flat.tsv");
    let ink_bgra = {
        let v = nested_u8(get(&evidence, "default_drawmode0_full_cell.ink_pixel"));
        assert_eq!(v[0], 0);
        [v[1], v[2], v[3], v[4]]
    };
    let bg_bgra = {
        let v = nested_u8(get(&evidence, "default_drawmode0_full_cell.non_ink_pixel"));
        [v[1], v[2], v[3], v[4]]
    };
    let ink = [ink_bgra[2], ink_bgra[1], ink_bgra[0], ink_bgra[3]];
    let bg = [bg_bgra[2], bg_bgra[1], bg_bgra[0], bg_bgra[3]];
    let image = TextImage {
        asset: Vec::new(),
        cell: None,
        width: 0,
        height: 0,
        tint: None,
    };
    let cell = |background: Option<[u8; 4]>| Texture {
        width: 8,
        height: 8,
        rgba: (0..64)
            .flat_map(|i| {
                if i == 0 {
                    ink
                } else {
                    background.unwrap_or([0; 4])
                }
            })
            .collect(),
    };
    let destination = |fill: [u8; 4]| vec![fill[0], fill[1], fill[2], fill[3]].repeat(64);
    let changed = |before: &[u8], after: &[u8]| -> usize {
        before
            .chunks_exact(4)
            .zip(after.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count()
    };

    let src = cell(Some(bg));
    let glyph = ImageGlyph::new(&image, &src).unwrap();
    let before = destination([10, 20, 30, 40]);
    let mut dst = before.clone();
    assert!(glyph.paint(&mut dst, 8, 8, 0, 0));
    assert_eq!(
        changed(&before, &dst),
        int(get(&evidence, "default_drawmode0_full_cell.changed_count")) as usize
    );
    assert_eq!(&dst[..4], &ink);
    assert!(dst[4..].chunks_exact(4).all(|p| p == bg));

    let src = cell(None);
    let glyph = ImageGlyph::new(&image, &src).unwrap();
    let before = destination([10, 20, 30, 40]);
    let mut dst = before.clone();
    assert!(glyph.paint(&mut dst, 8, 8, 0, 0));
    assert_eq!(changed(&before, &dst), 1);
    assert_eq!(&dst[..4], &ink);
    assert_eq!(&dst[4..], &before[4..]);

    assert_eq!(
        int(get(&evidence, "negative_x_clamped_to_zero.coordinate")),
        0
    );
    assert_eq!(
        get(&evidence, "right_edge_rejects_whole_cell.unchanged"),
        "true"
    );
    for (x, y) in [(1, 0), (0, 1)] {
        let mut dst = before.clone();
        assert!(!glyph.paint(&mut dst, 8, 8, x, y));
        assert_eq!(dst, before, "overhanging cell at ({x}, {y})");
    }
}
