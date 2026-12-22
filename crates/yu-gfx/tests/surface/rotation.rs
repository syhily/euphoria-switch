use yu_gfx::surface::Texture;
use yu_gfx::surface::rotation::PI;
use yu_gfx::surface::rotation::apply;
use yu_gfx::surface::rotation::corner;
use yu_gfx::surface::rotation::rotated;
use yu_test_support::evidence;
use yu_test_support::repo_str;

fn source(width: u32, height: u32) -> Texture {
    Texture {
        width,
        height,
        rgba: (0..width * height)
            .flat_map(|i| [i as u8 + 1, i as u8 + 11, i as u8 + 21, i as u8 + 31])
            .collect(),
    }
}

#[test]
fn reused_negative_rotation_keeps_target() {
    let input = source(3, 3);
    let mut target = Texture {
        width: 3,
        height: 3,
        rgba: vec![77; input.rgba.len()],
    };
    let before = target.rgba.clone();
    apply(&input, &mut target, -45);
    assert_eq!(target.rgba, before);
}

#[test]
fn rotation_4x4_45_under_crt_word_matches_fpcw_vector() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::ints;

    let evidence = evidence!("p0_fpcw_vectors.flat.tsv");
    let base = "dynamic.rotation_kernel_4x4_45.crt_word_0x027f";
    let input = source(4, 4);
    let out = rotated(&input, 45);
    assert_eq!((out.width, out.height), (4, 4));
    let pixels: Vec<&[u8]> = out.rgba.chunks_exact(4).collect();
    let drawn: Vec<i64> = pixels
        .iter()
        .enumerate()
        .filter(|(_, px)| **px != [0, 0, 0, 0] && **px != [204; 4])
        .map(|(i, _)| i as i64)
        .collect();
    assert_eq!(drawn, ints(get(&evidence, &format!("{base}.source_pixels_drawn"))));
    assert_eq!(
        pixels.iter().filter(|px| **px == [0, 0, 0, 0]).count() as i64,
        int(get(&evidence, &format!("{base}.zero_pixels")))
    );
    let (sin, cos) = (45.0_f64 * PI / 180.0).sin_cos();
    assert_eq!(
        (65536.0 * sin).trunc() as i64,
        int(get(&evidence, &format!("{base}.fixed_point_sin")))
    );
    let (cx, cy) = (2.0_f64, 2.0_f64);
    assert_eq!(
        corner(cx - cos * cx + sin * cy, cy - sin * cx - cos * cy).0,
        int(get(&evidence, &format!("{base}.corner_k0"))),
        "trunc(cx - cx·cos + cy·sin)"
    );
    let reset = get(
        &evidence,
        "dynamic.rotation_kernel_4x4_45.unicorn_reset_word_0x0000.source_pixels_drawn",
    );
    assert_eq!(reset.trim(), "[]", "the harness word matters: 0x0000 draws nothing");
}

#[test]
fn game_build_table_is_identical() {
    assert_eq!(
        repo_str!("/reverse/evidence/rotation_vectors_game.tsv"),
        repo_str!("/reverse/evidence/rotation_vectors.tsv")
    );
    let diff = evidence!("rotation_vectors_game_diff.flat.tsv");
    assert_eq!(yu_test_support::evidence::get(&diff, "identical"), "true");
    assert_eq!(yu_test_support::evidence::get(&diff, "rows"), "4380");
}

#[test]
fn matches_unicorn_vectors() {
    let mut cases = 0;
    for line in repo_str!("/reverse/evidence/rotation_vectors.tsv").lines() {
        if line.starts_with('#') || line.starts_with("width\t") {
            continue;
        }
        let mut fields = line.split('\t');
        let width = fields.next().unwrap().parse::<u32>().unwrap();
        let height = fields.next().unwrap().parse::<u32>().unwrap();
        let angle = fields.next().unwrap().parse::<i64>().unwrap();
        let input = source(width, height);
        let actual = rotated(&input, angle);
        let expected: Vec<_> = fields
            .next()
            .unwrap()
            .split(' ')
            .flat_map(|value| {
                let index = value.parse::<i64>().unwrap();
                match index {
                    -1 => [204; 4],
                    0 => [0; 4],
                    _ => {
                        let i = (index - 1) as usize * 4;
                        [input.rgba[i], input.rgba[i + 1], input.rgba[i + 2], input.rgba[i + 3]]
                    }
                }
            })
            .collect();
        assert_eq!(actual.rgba, expected, "size={width}x{height} angle={angle}");
        cases += 1;
    }
    assert_eq!(cases, 4380);
}
