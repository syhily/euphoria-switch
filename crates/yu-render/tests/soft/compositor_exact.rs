use yu_gfx::BlendMode;
use yu_gfx::FilterMode;
use yu_render::core::Surface;
use yu_test_support::repo_str;
use yu_test_support::soft::render::DrawImageStyle;
use yu_test_support::soft::render::ImageRef;
use yu_test_support::soft::render::draw_image;

fn parse_tsv(text: &str) -> Vec<Vec<i32>> {
    text.lines()
        .skip(1)
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.split('\t').map(|c| c.parse::<i32>().unwrap()).collect())
        .collect()
}

fn dst_pixel_rgba(x: i32, y: i32) -> [u8; 4] {
    let r = ((x * 97 + y * 13) & 255) as u8;
    let g = ((x * 53 + y * 29) & 255) as u8;
    let b = ((x * 37 + y * 11) & 255) as u8;
    let a = if (x + y) % 3 != 0 { 255 } else { 200 };
    [r, g, b, a]
}

#[test]
fn soft_draw_image_matches_game_compositor_rows_exactly() {
    let rows = parse_tsv(repo_str!("/reverse/evidence/cpu_blend_rows_game.tsv"));
    let mut checked = 0usize;
    let mut groups: std::collections::BTreeMap<(i32, i32, i32), Vec<Vec<i32>>> = Default::default();
    for r in rows {
        groups.entry((r[0], r[1], r[2])).or_default().push(r);
    }
    for ((m, a, f7e), entries) in groups {
        let mut dst = Surface::new(7, 5, [0; 4]);
        for y in 0..5 {
            for x in 0..7 {
                let px = dst_pixel_rgba(x, y);
                let off = (y as usize * 7 + x as usize) * 4;
                dst.rgba[off..off + 4].copy_from_slice(&px);
            }
        }
        let mut src_rgba = Vec::new();
        for y in 1..5 {
            let mut yrows: Vec<_> = entries.iter().filter(|r| r[4] == y).collect();
            yrows.sort_by_key(|r| r[3]);
            for r in &yrows {
                src_rgba.extend_from_slice(&[r[11] as u8, r[10] as u8, r[9] as u8, r[12] as u8]);
            }
        }
        draw_image(
            &mut dst,
            ImageRef {
                width: 5,
                height: 4,
                rgba: &src_rgba,
            },
            DrawImageStyle {
                x: 1.0,
                y: 1.0,
                dest_width: 5.0,
                dest_height: 4.0,
                layer_a: a as i16,
                blend: BlendMode::from_code(i64::from(m)).unwrap(),
                filter: FilterMode::Point,
                pixel_alpha: f7e == 1,
            },
            None,
        );
        for r in &entries {
            let (x, y) = (r[3] as usize, r[4] as usize);
            let at = (y * 7 + x) * 4;
            let px = &dst.rgba[at..at + 4];
            let want_rgba = [r[15] as u8, r[14] as u8, r[13] as u8, r[16] as u8];
            assert_eq!(px, &want_rgba, "rows_game m={m} a={a} f7e={f7e} x={x} y={y}");
            checked += 1;
        }
    }
    assert_eq!(checked, 1200);
}

#[test]
fn soft_draw_image_matches_game_compositor_capture_exactly() {
    let rows = parse_tsv(repo_str!("/reverse/evidence/cpu_blend_capture_game.tsv"));
    let mut groups: std::collections::BTreeMap<(i32, i32, i32, i32), Vec<Vec<i32>>> = Default::default();
    for r in rows {
        groups.entry((r[0], r[1], r[2], r[3])).or_default().push(r);
    }
    let mut checked = 0;
    for ((w, m, a, f7e), mut entries) in groups {
        entries.sort_by_key(|r| r[4]);
        let mut dst = Surface::new(w as u32, 1, [180, 120, 60, 255]);
        let mut src_rgba = Vec::new();
        for r in &entries {
            src_rgba.extend_from_slice(&[r[11] as u8, r[10] as u8, r[9] as u8, r[12] as u8]);
        }
        draw_image(
            &mut dst,
            ImageRef {
                width: w as u32,
                height: 1,
                rgba: &src_rgba,
            },
            DrawImageStyle {
                x: 0.0,
                y: 0.0,
                dest_width: w as f64,
                dest_height: 1.0,
                layer_a: a as i16,
                blend: BlendMode::from_code(i64::from(m)).unwrap(),
                filter: FilterMode::Point,
                pixel_alpha: f7e == 1,
            },
            None,
        );
        for (i, r) in entries.iter().enumerate() {
            let px = &dst.rgba[i * 4..i * 4 + 4];
            let want = [r[15] as u8, r[14] as u8, r[13] as u8, r[16] as u8];
            assert_eq!(px, &want, "capture m={m} a={a} f7e={f7e} w={w} i={i}");
            checked += 1;
        }
    }
    assert_eq!(checked, 76);
}
