use yu_gfx::SizeU32;
use yu_gfx::surface::Texture;
use yu_gfx::surface::scale::ScaleProfile;
use yu_gfx::surface::scale::bilinear;
use yu_gfx::surface::scale::bilinear_hundredths;
use yu_gfx::surface::scale::bilinear_pixel;
use yu_gfx::surface::scale::size4;
use yu_test_support::evidence;
use yu_test_support::repo_str;

use crate::support::generated;

#[test]
fn default_paths_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;

    let sdk = evidence!("default_paths.flat.tsv");
    let game = evidence!("default_paths_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("default_paths_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "5");
}

#[test]
fn hundredth_starts_match_the_0474_worker() {
    let evidence = repo_str!("/reverse/evidence/cgact_pixels.tsv");
    let mut checked = 0;
    for line in evidence.lines().filter(|line| line.starts_with("size2_fx_")) {
        let columns: Vec<&str> = line.split('\t').collect();
        assert_eq!(columns.len(), 7, "{line}");
        let (layers, command, width, height, expected) = (columns[1], columns[2], columns[4], columns[5], columns[6]);
        let mut pixels = Vec::new();
        let pixel_list = layers.rsplit_once(':').expect("layer spec").1;
        for pixel in pixel_list.split(';') {
            let byte: Vec<u8> = pixel.split(',').map(|v| v.parse().expect("layer byte")).collect();
            assert_eq!(byte.len(), 4, "{line}");
            pixels.extend_from_slice(&byte);
        }
        let src = Texture {
            width: 8,
            height: 1,
            rgba: pixels,
        };
        let mut fx = None;
        let mut fx2 = None;
        for kv in command.split(' ') {
            let (key, value) = kv.split_once('=').expect("key=value");
            match key {
                "FX" => fx = Some(value.parse::<i64>().expect("fx")),
                "FX2" => fx2 = Some(value.parse::<i64>().expect("fx2")),
                _ => {}
            }
        }
        let (fx, fx2) = (fx.expect("FX"), fx2.expect("FX2"));
        let size = SizeU32 {
            width: width.parse().expect("width"),
            height: height.parse().expect("height"),
        };
        let out = bilinear_hundredths(&src, size, [fx, 0, fx2, 100], ScaleProfile::Modern);
        let want: Vec<u8> = expected
            .split(';')
            .flat_map(|px| px.split(',').map(|v| v.parse().expect("pixel byte")))
            .collect();
        assert_eq!(out, want, "{}", columns[0]);
        checked += 1;
    }
    assert_eq!(checked, 15);
}

#[test]
fn threaded_matches_documented_differences() {
    let src = generated(3, 3);
    let size = SizeU32 { width: 5, height: 4 };
    let direct = bilinear(&src, size, [0, 0, 2, 2], ScaleProfile::Legacy);
    let threaded = bilinear(&src, size, [0, 0, 2, 2], ScaleProfile::Modern);
    for index in [5, 7, 10, 11, 12, 13, 14] {
        assert_ne!(
            &direct[index * 4..index * 4 + 4],
            &threaded[index * 4..index * 4 + 4],
            "index={index}"
        );
    }
    for (index, expected) in [
        (5, [84, 152, 157, 127]),
        (7, [121, 54, 187, 181]),
        (10, [158, 212, 131, 149]),
        (11, [134, 121, 146, 176]),
        (12, [110, 29, 159, 201]),
        (13, [128, 67, 174, 143]),
        (14, [146, 103, 189, 84]),
    ] {
        assert_eq!(&threaded[index * 4..index * 4 + 4], &expected, "index={index}");
    }
}

#[test]
fn direct_boundary_weights_match_documented_vectors() {
    assert_eq!(ScaleProfile::default(), ScaleProfile::Modern);
    let p00 = [10, 20, 30, 40];
    let p01 = [50, 60, 70, 80];
    let p10 = [90, 100, 110, 120];
    let p11 = [130, 140, 150, 160];
    for (fx, expected) in [
        (0, [50, 60, 70, 80]),
        (1, [50, 60, 70, 80]),
        (127, [69, 79, 89, 99]),
        (128, [70, 80, 90, 100]),
        (254, [89, 99, 109, 119]),
        (255, [89, 99, 109, 119]),
    ] {
        assert_eq!(
            bilinear_pixel(p00, p01, p10, p11, fx, 128, ScaleProfile::Legacy),
            expected,
            "fx={fx}"
        );
    }
    for (fy, expected) in [
        (0, [10, 20, 30, 40]),
        (1, [10, 20, 30, 40]),
        (127, [49, 59, 69, 79]),
        (128, [50, 60, 70, 80]),
        (254, [89, 99, 109, 119]),
        (255, [89, 99, 109, 119]),
    ] {
        assert_eq!(
            bilinear_pixel(p00, p01, p10, p11, 0, fy, ScaleProfile::Legacy),
            expected,
            "fy={fy}"
        );
    }
}

#[test]
fn bilinear_zero_fills_documented_out_of_range_regions() {
    let p00 = [10, 20, 30, 40];
    let p01 = [50, 60, 70, 80];
    let p10 = [90, 100, 110, 120];
    let p11 = [130, 140, 150, 160];
    let src = Texture {
        width: 2,
        height: 2,
        rgba: [p00, p01, p10, p11].concat(),
    };
    for profile in [ScaleProfile::Modern, ScaleProfile::Legacy] {
        for (region, size, expected) in [
            (
                [-1, 0, 1, 0],
                SizeU32 { width: 3, height: 1 },
                [[0; 4], p00, p01].concat(),
            ),
            (
                [0, 0, 2, 0],
                SizeU32 { width: 3, height: 1 },
                [p00, p01, [0; 4]].concat(),
            ),
            (
                [0, -1, 0, 1],
                SizeU32 { width: 1, height: 3 },
                [[0; 4], p00, p10].concat(),
            ),
            (
                [0, 0, 0, 2],
                SizeU32 { width: 1, height: 3 },
                [p00, p10, [0; 4]].concat(),
            ),
        ] {
            assert_eq!(bilinear(&src, size, region, profile), expected);
        }
    }
}

#[test]
fn direct_downscale_matches_documented_vector() {
    let src = generated(5, 4);
    let expected = [
        [11, 7, 101, 23],
        [85, 153, 159, 129],
        [159, 43, 217, 235],
        [160, 170, 190, 36],
        [106, 60, 120, 142],
        [52, 78, 178, 248],
        [54, 78, 24, 50],
        [128, 224, 82, 156],
        [202, 114, 140, 6],
    ]
    .concat();
    assert_eq!(
        bilinear(
            &src,
            SizeU32 { width: 3, height: 3 },
            [0, 0, 4, 3],
            ScaleProfile::Legacy,
        ),
        expected
    );
}

#[test]
fn size4_generic_ratios_and_wrapping_match_documented_rules() {
    let linear = |width, height| Texture {
        width,
        height,
        rgba: (0..width * height)
            .flat_map(|i| {
                let i = i as u8;
                [i, 10 + i, 20 + i, 30 + i]
            })
            .collect(),
    };
    let src = linear(5, 4);
    let expected = [0u8, 1, 2, 5, 6, 7, 10, 11, 12]
        .into_iter()
        .flat_map(|i| [i, 10 + i, 20 + i, 30 + i])
        .collect::<Vec<_>>();
    assert_eq!(
        size4(
            &src,
            SizeU32 { width: 3, height: 3 },
            [0, 0, 4, 3],
            ScaleProfile::Modern,
        ),
        Some(expected)
    );

    let src = linear(3, 3);
    let expected = [0u8, 1, 3, 4]
        .into_iter()
        .flat_map(|i| [i, 10 + i, 20 + i, 30 + i])
        .collect::<Vec<_>>();
    assert_eq!(
        size4(
            &src,
            SizeU32 { width: 2, height: 2 },
            [0, 0, 2, 2],
            ScaleProfile::Modern,
        ),
        Some(expected)
    );

    let src = Texture {
        width: 12,
        height: 12,
        rgba: vec![255; 12 * 12 * 4],
    };
    assert_eq!(
        size4(
            &src,
            SizeU32 { width: 1, height: 1 },
            [0, 0, 11, 11],
            ScaleProfile::Modern,
        ),
        Some(vec![56; 4])
    );
}
