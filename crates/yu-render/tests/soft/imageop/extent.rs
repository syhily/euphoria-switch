use yu_gfx::surface::glyph::apply_meido;
use yu_test_support::evidence;
use yu_test_support::soft::imageop::apply_resize;
use yu_test_support::soft::imageop::apply_trim;
use yu_test_support::soft::texture::Texture;

pub(super) fn tex(w: u32, h: u32) -> Texture {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            rgba.extend_from_slice(&[(x * 10) as u8, (y * 10) as u8, 7, 255]);
        }
    }
    Texture {
        width: w,
        height: h,
        rgba,
    }
}

fn px(t: &Texture, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * t.width + x) * 4) as usize;
    [t.rgba[i], t.rgba[i + 1], t.rgba[i + 2], t.rgba[i + 3]]
}

#[test]
fn resize_follows_official_geometry() {
    let mut t = tex(10, 10);

    apply_resize(&mut t, 5, 2, -3, -1).unwrap();
    assert_eq!((t.width, t.height), (12, 11), "newW=srcW+X+X2");

    assert_eq!(
        px(&t, 0, 0),
        [128, 128, 128, 0],
        "the expanded area is the engine's 0x80808000 fill (RE-EUPHORIA.md §7.7b)"
    );
    assert_eq!(px(&t, 5, 2), [0, 0, 7, 255], "original (0,0) lands at (X,Y)");
    assert_eq!(px(&t, 6, 3), [10, 10, 7, 255], "original (1,1)");
}

#[test]
fn resize_negative_margin_crops() {
    let mut t = tex(10, 10);

    apply_resize(&mut t, -4, -3, 0, 0).unwrap();
    assert_eq!((t.width, t.height), (6, 7));

    assert_eq!(px(&t, 0, 0), [40, 30, 7, 255]);
}

#[test]
fn resize_rejects_non_positive_and_too_large() {
    let mut t = tex(10, 10);
    assert!(apply_resize(&mut t, -20, 0, 0, 0).is_err(), "newW<1 should error");
    assert!(
        apply_resize(&mut t, 9000, 0, 0, 0).is_err(),
        "above 0x2000 should error"
    );
}

#[test]
fn trim_removes_fully_transparent_edges() {
    let mut t = Texture {
        width: 4,
        height: 4,
        rgba: vec![0; 4 * 4 * 4],
    };
    for y in 1..3 {
        for x in 1..3 {
            let i = ((y * 4 + x) * 4) as usize;
            t.rgba[i] = 9;
            t.rgba[i + 3] = 255;
        }
    }
    apply_trim(&mut t, 15);
    assert_eq!((t.width, t.height), (2, 2));
    assert_eq!(px(&t, 0, 0), [9, 0, 0, 255]);
}

#[test]
fn trim_honours_direction_mask() {
    let mut t = Texture {
        width: 2,
        height: 3,
        rgba: vec![0; 2 * 3 * 4],
    };

    for y in 1..3 {
        for x in 0..2 {
            let i = ((y * 2 + x) * 4) as usize;
            t.rgba[i + 3] = 255;
        }
    }
    apply_trim(&mut t, 8);
    assert_eq!(t.height, 2, "crops the top edge only");
    assert_eq!(t.width, 2, "width unchanged");
}

#[test]
fn trim_zero_mask_is_noop() {
    let mut t = Texture {
        width: 4,
        height: 4,
        rgba: vec![0; 4 * 4 * 4],
    };
    for y in 1..3 {
        for x in 1..3 {
            let i = ((y * 4 + x) * 4) as usize;
            t.rgba[i] = 9;
            t.rgba[i + 3] = 255;
        }
    }
    let before = t.rgba.clone();
    apply_trim(&mut t, 0);
    assert_eq!((t.width, t.height), (4, 4));
    assert_eq!(t.rgba, before);
}

#[test]
fn meido_matches_0474_unicorn_vectors() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::nested_u8;

    let evidence = evidence!("p0_tone_kernel_vectors.flat.tsv");
    let to_rgba = |bgra: &[u8]| -> Vec<u8> {
        bgra.chunks_exact(4)
            .flat_map(|px| [px[2], px[1], px[0], px[3]])
            .collect()
    };
    let sample = [
        [0u8, 64, 128, 7],
        [127, 128, 255, 200],
        [10, 100, 250, 0],
        [255, 0, 1, 255],
    ];
    let mut checked = 0;
    for key in [
        "0x0", "0x10101", "0x4080c0", "0x7f7f7f", "0x808080", "0x818181", "0xffffff", "0xff0080", "0xff40",
    ] {
        let set = i64::from_str_radix(key.trim_start_matches("0x"), 16).unwrap();
        let mut t = Texture {
            width: 2,
            height: 2,
            rgba: to_rgba(&sample.iter().flatten().copied().collect::<Vec<u8>>()),
        };
        apply_meido(&mut t, set);
        let want = to_rgba(&nested_u8(get(&evidence, &format!("meido.samples.{key}"))));
        assert_eq!(t.rgba, want, "SET={key}");
        checked += 4;
    }
    assert_eq!(checked, 36);
}

#[test]
fn meido_default_gain_is_identity() {
    let mut t = tex(2, 2);
    let before = t.rgba.clone();
    apply_meido(&mut t, 0x0080_8080);
    assert_eq!(t.rgba, before);
}
