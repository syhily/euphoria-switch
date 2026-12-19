use imagefilters::solid;
use yu_gfx::surface::merge::apply_merge_at_layers;
use yu_render::soft::imagefilters::*;
use yu_render::soft::texture::Texture;

use super::*;

#[test]
fn blur5_is_alpha_only_mask() {
    let mut t = Texture {
        width: 3,
        height: 3,
        rgba: vec![0; 36],
    };
    t.rgba[(1 * 3 + 1) * 4] = 200;
    t.rgba[(1 * 3 + 1) * 4 + 1] = 200;
    t.rgba[(1 * 3 + 1) * 4 + 2] = 200;
    t.rgba[(1 * 3 + 1) * 4 + 3] = 255;
    apply_blur_alpha_mask(&mut t, 1);
    let px = |x: usize, y: usize| &t.rgba[(y * 3 + x) * 4..(y * 3 + x) * 4 + 4];
    assert!(t.rgba.chunks_exact(4).all(|p| p[0] == 0 && p[1] == 0 && p[2] == 0));

    assert_eq!(px(1, 1)[3], 28, "center: 85/3");
    assert_eq!(px(0, 1)[3], 42, "left: 127/3");
    assert_eq!(px(0, 0)[3], 63, "corner: 127/2");
}

#[test]
fn alpha_aware_blur_averages_alpha_too() {
    let mut t = Texture {
        width: 3,
        height: 1,
        rgba: vec![0, 0, 0, 10, 100, 0, 0, 20, 200, 0, 0, 30],
    };
    apply_blur_h(&mut t, 1, true);
    assert_eq!(t.rgba[0], 50);
    assert_eq!(t.rgba[3], 15, "alpha joins the horizontal average");
    assert_eq!(t.rgba[7], 20, "three-pixel window: (10+20+30)/3");
    assert_eq!(t.rgba[11], 25);
}

#[test]
fn zero_params_are_identity() {
    let base = solid(4, 4, [10, 20, 30, 255]);
    for f in [
        (|t: &mut Texture| apply_rotation(t, 0)) as fn(&mut Texture),
        |t: &mut Texture| apply_akarusa(t, 128),
    ] {
        let mut t = base.clone();
        f(&mut t);
        assert_eq!(t.rgba, base.rgba);
    }
    let mut t = base.clone();
    apply_blur(&mut t, 0, false);
    assert_eq!(t.rgba, base.rgba);
    let mut t = base.clone();
    apply_mosaic(&mut t, 1);
    assert_eq!(t.rgba, base.rgba);
    let mut t = base.clone();
    apply_raster(&mut t, 0, 0, RasterAxis::Horizontal);
    assert_eq!(t.rgba, base.rgba);
    let mut t = base.clone();
    apply_whirlpool(&mut t, 0);
    assert_eq!(t.rgba, base.rgba);
    let mut seed = 1u32;
    let mut t = base.clone();
    apply_diffusion(&mut t, 1, &mut seed);
    assert_eq!(t.rgba, base.rgba, "SET/2 = 0 ⇒ no swap");
}

#[test]
fn merge_transparent_upper_keeps_lower() {
    let mut lower = solid(1, 1, [10, 20, 30, 255]);
    let upper = solid(1, 1, [200, 200, 200, 0]);
    apply_merge(&mut lower, &upper, false);
    assert_eq!(&lower.rgba[0..4], &[10, 20, 30, 255]);
}

#[test]
fn merge2_opaque_upper_uses_merge_color_tail() {
    let mut lower = solid(1, 1, [10, 20, 30, 255]);
    let upper = solid(1, 1, [200, 100, 50, 255]);
    apply_merge(&mut lower, &upper, true);
    assert_eq!(&lower.rgba[0..4], &[200, 100, 50, 255]);

    let mut lower = solid(1, 1, [10, 20, 30, 255]);
    apply_merge(&mut lower, &upper, false);
    assert_eq!(&lower.rgba[0..4], &[200, 100, 50, 255]);
}

#[test]
fn merge_lands_upper_at_offset_and_clips() {
    let mut lower = solid(8, 8, [10, 20, 30, 255]);
    let upper = solid(3, 2, [200, 100, 50, 255]);

    apply_merge_at_layers(&mut lower, &upper, false, 5, 4, 256, 256);
    let px = |x: usize, y: usize| &lower.rgba[(y * 8 + x) * 4..(y * 8 + x) * 4 + 4];
    assert_eq!(
        &px(5, 4)[0..3],
        &[200, 100, 50],
        "the landing top-left = the upper-layer pixel"
    );
    assert_eq!(&px(7, 5)[0..3], &[200, 100, 50], "the landing bottom-right corner");
    assert_eq!(
        &px(4, 4)[0..3],
        &[10, 20, 30],
        "left of the landing point stays uncovered"
    );
    assert_eq!(
        &px(7, 3)[0..3],
        &[10, 20, 30],
        "above the landing point stays uncovered"
    );

    let mut lower = solid(8, 8, [10, 20, 30, 255]);
    apply_merge_at_layers(&mut lower, &upper, false, 7, 7, 256, 256);
    let px = |x: usize, y: usize| &lower.rgba[(y * 8 + x) * 4..(y * 8 + x) * 4 + 4];
    assert_eq!(&px(7, 7)[0..3], &[200, 100, 50]);
    assert_eq!(&px(6, 7)[0..3], &[10, 20, 30]);
    assert_eq!(&px(7, 6)[0..3], &[10, 20, 30]);
}

#[test]
fn bitwise_lands_upper_at_offset() {
    let mut lower = solid(4, 4, [0b1100_0000, 0, 0, 255]);
    let upper = solid(2, 2, [0b1010_0000, 0, 0, 255]);
    apply_bitwise_at(&mut lower, &upper, true, 2, 1);
    let px = |x: usize, y: usize| lower.rgba[(y * 4 + x) * 4];

    assert_eq!(px(2, 1), 0b0110_0000);
    assert_eq!(px(3, 2), 0b0110_0000);
    assert_eq!(px(1, 1), 0b1100_0000);
    assert_eq!(px(2, 0), 0b1100_0000);
}

#[test]
fn merge_negative_offset_skips_upper_origin() {
    let mut lower = solid(4, 4, [10, 20, 30, 255]);
    let upper = solid(2, 2, [200, 100, 50, 255]);
    apply_merge_at_layers(&mut lower, &upper, false, -1, -1, 256, 256);
    let px = |x: usize, y: usize| &lower.rgba[(y * 4 + x) * 4..(y * 4 + x) * 4 + 4];

    assert_eq!(&px(0, 0)[0..3], &[200, 100, 50]);
    assert_eq!(&px(1, 1)[0..3], &[10, 20, 30]);
}

#[test]
fn bitwise_applies_to_rgb_only() {
    let mut lower = solid(1, 1, [0b1100_0000, 0b1010_1010, 0xff, 200]);
    let upper = solid(1, 1, [0b1111_0000, 0b0101_0101, 0x0f, 0]);
    apply_bitwise(&mut lower, &upper, false);
    assert_eq!(&lower.rgba[0..4], &[0b1100_0000, 0b0000_0000, 0x0f, 200]);
    let mut lower = solid(1, 1, [0b1100_0000, 0, 0xff, 200]);
    let upper = solid(1, 1, [0b1111_0000, 0, 0x0f, 0]);
    apply_bitwise(&mut lower, &upper, true);
    assert_eq!(lower.rgba[0], 0b0011_0000);
}

pub fn merge_reference(lower: &Texture, upper: &Texture, merge2: bool) -> Texture {
    merge_reference_layers(lower, upper, merge2, 256, 256)
}

pub fn merge_reference_layers(lower: &Texture, upper: &Texture, merge2: bool, src_la: u32, dst_la: u32) -> Texture {
    let t1 = |d: i64, s: i64| d * s / 255;
    let t2 = |a: i64, s: i64| if a == 0 { 0 } else { 256 * s / a };
    let mut out = lower.clone();
    let w = out.width.min(upper.width);
    let h = out.height.min(upper.height);
    for y in 0..h {
        for x in 0..w {
            let ui = ((y * upper.width + x) * 4) as usize;
            let li = ((y * out.width + x) * 4) as usize;
            let la = i64::from(out.rgba[li + 3]);
            let ua = i64::from(upper.rgba[ui + 3]);
            let d = if merge2 { la * i64::from(dst_la) >> 8 } else { la };
            let alpha;
            if src_la == 256 {
                alpha = (d + ua - t1(d, ua)) & 255;
                let weight = t2(alpha, ua);
                for c in 0..3 {
                    let old = i64::from(out.rgba[li + c]);
                    let delta = i64::from(upper.rgba[ui + c]) - old;
                    out.rgba[li + c] = (old + (delta * weight >> 8)) as u8;
                }
            } else if merge2 {
                let t = (ua + 1) * d >> 8;
                let w2 = (ua - t) * i64::from(src_la) >> 8;
                alpha = (d + w2) & 255;
                for c in 0..3 {
                    let old = i64::from(out.rgba[li + c]);
                    let delta = (i64::from(upper.rgba[ui + c]) - old) * i64::from(src_la) >> 8;
                    out.rgba[li + c] = (old + delta * ua / (alpha + 1)) as u8;
                }
            } else {
                let w2 = (ua - t1(la, ua)) * i64::from(src_la) >> 8;
                alpha = (la + w2) & 255;
                let weight = t2(alpha, ua) * i64::from(src_la);
                for c in 0..3 {
                    let old = i64::from(out.rgba[li + c]);
                    let delta = i64::from(upper.rgba[ui + c]) - old;
                    out.rgba[li + c] = (old + (delta * weight >> 16)) as u8;
                }
            }
            out.rgba[li + 3] = alpha as u8;
        }
    }
    out
}

#[test]
fn merge_writes_alpha_so_cleared_target_stays_visible() {
    let mut lower = Texture {
        width: 2,
        height: 1,
        rgba: vec![0, 0, 0, 0, 0, 0, 0, 0],
    };
    let upper = Texture {
        width: 2,
        height: 1,
        rgba: vec![255, 0, 0, 255, 255, 0, 0, 255],
    };
    apply_merge(&mut lower, &upper, false);
    assert_eq!(&lower.rgba[..4], &[255, 0, 0, 255]);
    assert_eq!(&lower.rgba[4..8], &[255, 0, 0, 255]);
}

#[test]
fn merge_ignores_hidden_lower_rgb_where_lower_is_transparent() {
    let mut lower = Texture {
        width: 1,
        height: 1,
        rgba: vec![159, 117, 122, 0],
    };

    let upper = Texture {
        width: 1,
        height: 1,
        rgba: vec![255, 0, 0, 128],
    };
    apply_merge(&mut lower, &upper, false);
    assert_eq!(
        &lower.rgba[..3],
        &[255, 0, 0],
        "lower alpha=0 ⇒ its RGB must carry no weight"
    );
    assert_eq!(lower.rgba[3], 128, "the result alpha is exactly the upper alpha");
}

#[test]
fn merge_over_opaque_lower_is_plain_interpolation() {
    let mut lower = Texture {
        width: 1,
        height: 1,
        rgba: vec![40, 120, 200, 255],
    };
    let upper = Texture {
        width: 1,
        height: 1,
        rgba: vec![220, 30, 20, 128],
    };
    apply_merge(&mut lower, &upper, false);
    assert_eq!(lower.rgba[3], 255, "opaque lower layer ⇒ opaque result");
    assert_eq!(&lower.rgba[..3], &[130, 75, 110], "(220·128 + 40·127)/255 = 130, etc.");
}
