use yu_render::soft::imageop::Transition2Params;
use yu_render::soft::imageop::blend_transition;
use yu_render::soft::imageop::transition_into;
use yu_render::soft::imageop::transition_pixel;
use yu_render::soft::imageop::transition2_into;
use yu_render::soft::imageop::transition2_pixel;
use yu_render::soft::imageop::transition2_weight_table;
use yu_render::soft::texture::Texture;
use yu_test_support::repo_str;

use crate::imageop::support::solid;
use crate::imageop::support::tex;

#[test]
fn blend_transition_endpoints_and_midpoint() {
    let from = tex(1, 1, [0, 0, 0, 255]);
    let to = tex(1, 1, [200, 100, 50, 255]);

    assert_eq!(
        blend_transition(&from, &to, 0, None).rgba,
        vec![0, 0, 0, 255],
        "SET=0 uses the from-anchored integer branch"
    );
    assert_eq!(
        blend_transition(&from, &to, 255, None).rgba,
        vec![200, 100, 50, 255],
        "SET=255 → k=256 = bit-exact new image"
    );
    assert_eq!(
        blend_transition(&from, &to, 400, None).rgba,
        vec![200, 100, 50, 255],
        "SET over the cap also clamps to k=256"
    );

    assert_eq!(
        blend_transition(&from, &to, 127, None).rgba,
        vec![100, 50, 25, 255],
        "SET=127 uses the independent pavgb midpoint"
    );
    assert_eq!(
        blend_transition(&from, &to, 128, None).rgba,
        vec![100, 50, 25, 255],
        "SET=128 uses the to-anchored integer branch"
    );
}

#[test]
fn blend_transition_uses_to_size_and_zero_pads_from() {
    let from = tex(1, 1, [255, 255, 255, 255]);
    let to = tex(2, 1, [0, 0, 0, 0]);
    let out = blend_transition(&from, &to, 0, None);
    assert_eq!((out.width, out.height), (2, 1));
    assert_eq!(out.rgba.len(), 8);

    assert_eq!(&out.rgba[0..4], &[254, 254, 254, 254]);
    assert_eq!(&out.rgba[4..8], &[0, 0, 0, 0]);
}

#[test]
fn blend_transition_applies_channel_math_to_transparent_pixels() {
    let from = tex(1, 1, [255, 255, 255, 0]);
    let to = tex(1, 1, [34, 2, 16, 26]);
    let out = blend_transition(&from, &to, 204, None);
    assert_eq!(out.rgba, vec![78, 52, 63, 20]);

    let rev = blend_transition(&to, &from, 204, None);
    assert_eq!(rev.rgba, vec![210, 204, 207, 5]);
}

#[test]
fn transition_matches_0474_handler_for_every_t() {
    check_transition(repo_str!("/reverse/evidence/cpu_blend_transition.tsv"));
}

#[test]
fn transition_matches_game_build_handler_for_every_t() {
    check_transition(repo_str!("/reverse/evidence/cpu_blend_transition_game.tsv"));
}

fn check_transition(text: &str) {
    let mut checked = 0;
    for line in text.lines().skip(1).filter(|line| !line.is_empty()) {
        let mut columns = line.split('\t');
        let pair: u8 = columns.next().unwrap().parse().unwrap();
        let width: u32 = columns.next().unwrap().parse().unwrap();
        let t: i64 = columns.next().unwrap().parse().unwrap();
        let pixels: Vec<u8> = columns.next().unwrap().split(',').map(|v| v.parse().unwrap()).collect();
        let (a, b) = match pair {
            0 => ([0, 0, 255, 255], [255, 0, 0, 255]),
            1 => ([1, 3, 5, 10], [200, 100, 50, 20]),
            _ => panic!("pair {pair}"),
        };
        let from = Texture {
            width,
            height: 1,
            rgba: a.repeat(width as usize),
        };
        let to = Texture {
            width,
            height: 1,
            rgba: b.repeat(width as usize),
        };
        assert_eq!(
            blend_transition(&from, &to, t, None).rgba,
            pixels,
            "pair={pair} width={width} T={t}"
        );
        checked += 1;
    }
    assert_eq!(checked, 3 * 257 + 3 * 9);
}

fn blend_reference(from: &Texture, to: &Texture, blend: i64) -> Texture {
    let f = (blend.clamp(0, 255) as u32) + 1;
    let (w, h) = (to.width, to.height);
    let mut out = vec![0u8; (w as usize) * (h as usize) * 4];
    for y in 0..h as usize {
        for x in 0..w as usize {
            let d = (y * w as usize + x) * 4;
            let ti = if d + 4 <= to.rgba.len() { d } else { 0 };
            let fi = if x < from.width as usize && y < from.height as usize {
                (y * from.width as usize + x) * 4
            } else {
                usize::MAX
            };
            let mut px_to = [0u8; 4];
            let mut px_from = [0u8; 4];
            for c in 0..4 {
                px_to[c] = to.rgba.get(ti + c).copied().unwrap_or(0);
                px_from[c] = if fi == usize::MAX {
                    0
                } else {
                    from.rgba.get(fi + c).copied().unwrap_or(0)
                };
            }
            let scalar_tail = w % 2 == 1 && x == w as usize - 1;
            out[d..d + 4].copy_from_slice(&transition_pixel(px_from, px_to, f, scalar_tail));
        }
    }
    Texture {
        width: w,
        height: h,
        rgba: out,
    }
}

#[test]
fn blend_transition_span_optimization_is_bit_exact() {
    let mut seed = 0x1234_5678_9abc_def0u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for case in 0..64 {
        let tw = 1 + (next() % 37) as u32;
        let th = 1 + (next() % 29) as u32;
        let fw = 1 + (next() % 41) as u32;
        let fh = 1 + (next() % 33) as u32;
        let mut to = Texture {
            width: tw,
            height: th,
            rgba: vec![0; (tw * th * 4) as usize],
        };
        let mut from = Texture {
            width: fw,
            height: fh,
            rgba: vec![0; (fw * fh * 4) as usize],
        };
        for byte in to.rgba.iter_mut() {
            *byte = (next() % 256) as u8;
        }
        for byte in from.rgba.iter_mut() {
            *byte = (next() % 256) as u8;
        }

        if case % 3 == 0 {
            let y = (next() % th as u64) as usize;
            for byte in &mut to.rgba[y * tw as usize * 4..(y + 1) * tw as usize * 4] {
                *byte = 0;
            }
        }
        let blend = (next() % 257) as i64;
        assert_eq!(
            blend_transition(&from, &to, blend, None),
            blend_reference(&from, &to, blend),
            "case {case} (to {tw}x{th}, from {fw}x{fh}, blend {blend})"
        );
    }
}

#[test]
fn transition_into_writes_only_anchored_rect() {
    let base = solid(4, 4, [10, 20, 30, 255]);
    let from = solid(2, 2, [0, 0, 0, 255]);
    let to = solid(2, 2, [200, 100, 50, 255]);

    let out = transition_into(base.clone(), &from, &to, 1, 1, 255);
    let px = |x: usize, y: usize| {
        let i = (y * 4 + x) * 4;
        &out.rgba[i..i + 4]
    };
    assert_eq!(px(1, 1), &[200, 100, 50, 255]);
    assert_eq!(px(2, 2), &[200, 100, 50, 255]);
    assert_eq!(
        px(0, 0),
        &[10, 20, 30, 255],
        "outside the rect keeps the target's old pixels"
    );
    assert_eq!(px(3, 3), &[10, 20, 30, 255]);

    let out = transition_into(base, &from, &to, -1, -1, 255);
    let px = |x: usize, y: usize| {
        let i = (y * 4 + x) * 4;
        &out.rgba[i..i + 4]
    };
    assert_eq!(px(0, 0), &[200, 100, 50, 255], "source (1,1) lands at target (0,0)");
    assert_eq!(px(3, 0), &[10, 20, 30, 255], "outside the rect is unchanged");
}

#[test]
fn transition2_endpoints_copy_sources() {
    let base = solid(2, 2, [1, 2, 3, 4]);
    let from = solid(2, 2, [200, 0, 0, 255]);
    let to = solid(2, 2, [0, 100, 0, 128]);
    let mask = solid(2, 2, [0, 0, 0, 255]);
    let a = transition2_into(
        base.clone(),
        &from,
        &to,
        &mask,
        Transition2Params {
            dx: 0,
            dy: 0,
            set: 0,
            set2: 256,
        },
    );
    assert_eq!(&a.rgba[0..4], &[200, 0, 0, 255]);
    let b = transition2_into(
        base,
        &from,
        &to,
        &mask,
        Transition2Params {
            dx: 0,
            dy: 0,
            set: 255,
            set2: 256,
        },
    );
    assert_eq!(&b.rgba[0..4], &[0, 100, 0, 128]);
}

#[test]
fn transition2_hard_threshold_uses_mask_blue() {
    let base = solid(2, 1, [0, 0, 0, 0]);
    let from = solid(2, 1, [200, 0, 0, 255]);
    let to = solid(2, 1, [0, 100, 0, 255]);

    let mask = Texture {
        width: 2,
        height: 1,
        rgba: vec![0, 0, 0, 255, 0, 0, 255, 255],
    };
    let out = transition2_into(
        base,
        &from,
        &to,
        &mask,
        Transition2Params {
            dx: 0,
            dy: 0,
            set: 128,
            set2: 256,
        },
    );
    assert_eq!(&out.rgba[0..4], &[0, 100, 0, 255], "mask=0 → source B");
    assert_eq!(&out.rgba[4..8], &[200, 0, 0, 255], "mask=255 → source A");
}

#[test]
fn transition2_zero_contrast_is_uniform_blend() {
    let a = [200u8, 0, 0, 255];
    let b = [0u8, 100, 0, 255];
    let table = transition2_weight_table(128, 0);

    assert_eq!(table[0], 129);
    assert_eq!(table[255], 129);
    let out = transition2_pixel(a, b, table[0]);

    assert_eq!(out[0], 101);
    assert_eq!(out[1], 50);
}
