use yu_gfx::surface::merge::apply_merge_at_layers;
use yu_gfx::surface::Texture;
use yu_test_support::{evidence, repo_str};

fn rgba(text: &str) -> [u8; 4] {
    let inner = text.trim_matches(|c| c == '(' || c == ')');
    let mut out = [0u8; 4];
    for (slot, value) in out.iter_mut().zip(inner.split(", ")) {
        *slot = value.parse().unwrap();
    }
    out
}

#[test]
fn matches_22540_unicorn_vectors() {
    let mut cases = 0;
    let mut direct_probes = 0;
    for line in repo_str!("/reverse/evidence/merge_golden_full.tsv")
        .lines()
        .skip(1)
    {
        let mut fields = line.split('\t');
        let (kernel, path) = (fields.next().unwrap(), fields.next().unwrap());
        let dst = rgba(fields.next().unwrap());
        let src = rgba(fields.next().unwrap());
        let d: u32 = fields.next().unwrap().parse().unwrap();
        let s: u32 = fields.next().unwrap().parse().unwrap();
        let expected = rgba(fields.next().unwrap());
        let (merge2, src_alpha, dst_alpha) = match (kernel, path) {
            ("0x4025e4", "MERGE") => (false, 256, 256),
            ("0x402514", "MERGE-alpha") => (false, s, 256),
            ("0x402444", "MERGE2") => (true, 256, d),
            ("0x402340", "MERGE2-dual") if s != 256 => (true, s, d),
            ("0x402340", "MERGE2-dual") => {
                direct_probes += 1;
                continue;
            }
            _ => panic!("unexpected row {kernel} {path}"),
        };
        let mut lower = Texture {
            width: 1,
            height: 1,
            rgba: dst.to_vec(),
        };
        let upper = Texture {
            width: 1,
            height: 1,
            rgba: src.to_vec(),
        };
        apply_merge_at_layers(&mut lower, &upper, merge2, 0, 0, src_alpha, dst_alpha);
        assert_eq!(
            lower.rgba, expected,
            "{path} dst={dst:?} src={src:?} D={d} S={s}"
        );
        cases += 1;
    }
    assert_eq!((cases, direct_probes), (20580, 1960));
}

fn one(initial: [u8; 4], upper: [u8; 4]) -> (Texture, Texture) {
    (
        Texture {
            width: 1,
            height: 1,
            rgba: initial.to_vec(),
        },
        Texture {
            width: 1,
            height: 1,
            rgba: upper.to_vec(),
        },
    )
}

fn golden(kernel: &str, dst: [u8; 4], src: [u8; 4], d: u32, s: u32) -> [u8; 4] {
    let text = |px: [u8; 4]| format!("({})", px.map(|b: u8| b.to_string()).join(", "));
    let evidence = repo_str!("/reverse/evidence/merge_golden_full.tsv");
    let line = evidence
        .lines()
        .skip(1)
        .find(|line| {
            let mut f = line.split('\t');
            f.next() == Some(kernel)
                && f.next().is_some()
                && f.next() == Some(text(dst).as_str())
                && f.next() == Some(text(src).as_str())
                && f.next() == Some(d.to_string().as_str())
                && f.next() == Some(s.to_string().as_str())
        })
        .unwrap_or_else(|| panic!("no {kernel} row for dst={dst:?} src={src:?} D={d} S={s}"));
    rgba(line.split('\t').nth(6).unwrap())
}

#[test]
fn dispatch_cases_match_their_golden_rows() {
    let lookup = golden;
    for (merge2, src_alpha, dst_alpha, initial, upper) in [
        (false, 256, 256, [50, 60, 70, 0], [200, 100, 50, 1]),
        (false, 256, 256, [50, 60, 70, 128], [200, 100, 50, 128]),
        (false, 256, 256, [50, 60, 70, 255], [200, 100, 50, 255]),
        (false, 200, 256, [50, 60, 70, 0], [200, 100, 50, 2]),
        (true, 256, 256, [50, 60, 70, 0], [200, 100, 50, 1]),
        (true, 256, 256, [50, 60, 70, 255], [200, 100, 50, 255]),
        (true, 128, 128, [50, 60, 70, 128], [200, 100, 50, 128]),
        (true, 1, 256, [50, 60, 70, 0], [200, 100, 50, 100]),
        (true, 256, 128, [50, 60, 70, 200], [200, 100, 50, 0]),
    ] {
        let kernel = match (merge2, src_alpha, dst_alpha) {
            (false, 256, _) => "0x4025e4",
            (false, _, _) => "0x402514",
            (true, 256, _) => "0x402444",
            (true, _, _) => "0x402340",
        };
        let expected = lookup(kernel, initial, upper, dst_alpha, src_alpha);
        let (mut lower, upper_tex) = one(initial, upper);
        apply_merge_at_layers(&mut lower, &upper_tex, merge2, 0, 0, src_alpha, dst_alpha);
        assert_eq!(
            lower.rgba, expected,
            "{kernel} merge2={merge2} S={src_alpha} D={dst_alpha}"
        );
    }
}

#[test]
fn overflow_vectors_match_the_reachable_kernels() {
    use yu_test_support::evidence::{get, int, nested_u8};
    let evidence = evidence!("merge_overflow_vectors.flat.tsv");
    let px4 = |path: &str| -> [u8; 4] {
        let v = nested_u8(get(&evidence, path));
        [v[0], v[1], v[2], v[3]]
    };
    let dual = px4("dual_probe");
    let (mut lower, upper) = one([50, 60, 70, 255], [200, 100, 50, 255]);
    apply_merge_at_layers(&mut lower, &upper, true, 0, 0, 256, 256);
    assert_eq!(
        lower.rgba,
        golden("0x402444", [50, 60, 70, 255], [200, 100, 50, 255], 256, 256),
        "S = 256 dispatches 0x402444"
    );
    assert_ne!(
        lower.rgba, dual,
        "the direct 0x402340 probe is not what any command reaches at S = 256"
    );
    let count = (0..)
        .take_while(|i| {
            evidence
                .iter()
                .any(|(p, _)| p == &format!("scalar_alpha.{i}.S"))
        })
        .count();
    assert!(count >= 3);
    for i in 0..count {
        let base = format!("scalar_alpha.{i}");
        let s = int(get(&evidence, &format!("{base}.S"))) as u32;
        let (mut lower, upper) = one(px4(&format!("{base}.dst")), px4(&format!("{base}.src")));
        assert_eq!(
            get(&evidence, &format!("{base}.matches_wrapped")),
            "true",
            "the harness model reproduces the official kernel"
        );
        if s > 256 {
            assert!(matches!(s, 4096 | 65535), "unreachable S values only");
            continue;
        }
        apply_merge_at_layers(&mut lower, &upper, false, 0, 0, s, 256);
        assert_eq!(
            lower.rgba,
            px4(&format!("{base}.official")),
            "0x402514 S={s}"
        );
    }
}

#[test]
fn merge_copy_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("merge_copy_vectors.flat.tsv");
    let game = evidence!("merge_copy_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("merge_copy_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "3");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    for (twin, name) in [("merge", "merge"), ("merge2", "merge2")] {
        assert_eq!(
            get(&diff, &format!("twins.{twin}")),
            get(&check, &format!("code.{name}.generated")),
            "{twin}"
        );
    }
}

#[test]
fn merge2_region_and_dual_alpha_match_the_handler_vectors() {
    use yu_test_support::evidence::{get, int, ints, nested_u8};
    let evidence = evidence!("merge_copy_vectors.flat.tsv");
    let px4 = |path: &str| -> [u8; 4] {
        let v = nested_u8(get(&evidence, path));
        [v[0], v[1], v[2], v[3]]
    };
    let calls = |path: &str| -> Vec<String> {
        get(&evidence, path)
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split(',')
            .map(|s| s.trim().trim_matches('"').to_string())
            .collect()
    };
    let source = px4("opaque_region.changed_pixel");
    let target = [50, 60, 70, 255];
    let mut lower = Texture {
        width: 4,
        height: 4,
        rgba: target.repeat(16),
    };
    let upper = Texture {
        width: 4,
        height: 4,
        rgba: source.repeat(16),
    };
    let kernels = calls("opaque_region.kernel_calls");
    assert_eq!(kernels[0], "0x43605c", "the MERGE dispatcher");
    assert!(kernels[1..].iter().all(|k| k == "0x402444"), "{kernels:?}");
    apply_merge_at_layers(&mut lower, &upper, true, 1, 1, 256, 255);
    let changed: Vec<i64> = lower
        .rgba
        .chunks_exact(4)
        .enumerate()
        .filter(|(_, p)| *p != target)
        .map(|(i, _)| i as i64)
        .collect();
    assert_eq!(
        changed,
        ints(get(&evidence, "opaque_region.changed_indices"))
    );
    assert!(lower
        .rgba
        .chunks_exact(4)
        .all(|p| *p == source || *p == target));
    assert_eq!(get(&evidence, "opaque_region.outside_unchanged"), "true");

    let src_alpha = int(get(&evidence, "dual_alpha_dispatch.source_alpha")) as u32;
    let dst_alpha = int(get(&evidence, "dual_alpha_dispatch.target_alpha")) as u32;
    assert_eq!(
        calls("dual_alpha_dispatch.kernel_calls"),
        vec!["0x402340"; 4]
    );
    let mut semi = source;
    semi[3] = src_alpha.min(255) as u8;
    let (mut lower, upper) = one(target, semi);
    apply_merge_at_layers(&mut lower, &upper, true, 0, 0, src_alpha, dst_alpha);
    assert_eq!(lower.rgba, px4("dual_alpha_dispatch.official"));
    assert_eq!(
        nested_u8(get(&evidence, "dual_alpha_dispatch.formula")),
        nested_u8(get(&evidence, "dual_alpha_dispatch.official"))
    );
}
