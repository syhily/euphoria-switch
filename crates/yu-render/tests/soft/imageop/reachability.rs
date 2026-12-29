use yu_test_support::evidence;
use yu_test_support::soft::texture::Texture;

#[test]
fn reachability_vectors_match_the_kernels() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::nested_u8;
    use yu_test_support::soft::imagefilters::apply_saido;

    let evidence = evidence!("reachability_vectors.flat.tsv");
    let to_rgba = |bgra: &[u8]| -> Vec<u8> {
        bgra.chunks_exact(4)
            .flat_map(|px| [px[2], px[1], px[0], px[3]])
            .collect()
    };
    let source = nested_u8(get(&evidence, "saido_kernel_32.input"));
    for set in [32, 128, 200] {
        assert_eq!(nested_u8(get(&evidence, &format!("saido_kernel_{set}.input"))), source);
        let mut t = Texture {
            width: 2,
            height: 2,
            rgba: to_rgba(&source),
        };
        apply_saido(&mut t, set);
        assert_eq!(
            t.rgba,
            to_rgba(&nested_u8(get(&evidence, &format!("saido_kernel_{set}.output")))),
            "SAIDO {set}"
        );
        assert_eq!(get(&evidence, &format!("saido_kernel_{set}.matches_reference")), "true");
    }
    for (angle, key) in [
        (0, "0"),
        (360, "360"),
        (180, "180"),
        (45, "45"),
        (90, "90"),
        (270, "270"),
    ] {
        let src = Texture {
            width: 2,
            height: 2,
            rgba: to_rgba(&source),
        };
        let out = yu_gfx::surface::rotation::rotated(&src, angle);
        assert_eq!(
            out.rgba,
            to_rgba(&nested_u8(get(&evidence, &format!("rotation_kernel_{key}.pixels")))),
            "ROTATION {angle}"
        );
        if angle == 0 || angle == 360 {
            assert_eq!(get(&evidence, &format!("rotation_kernel_{key}.equals_source")), "true");
        }
    }
    let list = |path: &str| -> Vec<i64> {
        get(&evidence, path)
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split(',')
            .map(|v| v.trim().parse().unwrap())
            .collect()
    };
    assert_eq!(list("summary.saido_distinct_sets"), vec![32, 128, 200]);
    assert_eq!(list("summary.rotation_identity_angles"), vec![0, 360]);
    assert_eq!(list("summary.rotation_reverse_angles"), vec![180]);
}
