use yu_gfx::surface::engine_row::MmxRowState;
use yu_gfx::surface::engine_row::blend_masked_engine_row;
use yu_gfx::surface::engine_row::blend_unmasked_engine_row;
use yu_gfx::surface::kernels::KernelBuild;

fn decode_hex(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i < bytes.len() {
        out.push(u8::from_str_radix(std::str::from_utf8(&bytes[i..i + 2]).unwrap(), 16).unwrap());
        i += 2;
    }
    out
}

fn evidence_raw(name: &str) -> &'static str {
    match name {
        "row_kernel_vectors.json" => {
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../reverse/evidence/row_kernel_vectors.json"
            ))
        }
        "row_kernel_vectors_game.json" => include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../reverse/evidence/row_kernel_vectors_game.json"
        )),
        _ => unreachable!(),
    }
}

#[test]
fn masked_engine_row_matches_vectors() {
    for (build, file) in [
        (KernelBuild::Sdk, "row_kernel_vectors.json"),
        (KernelBuild::Game, "row_kernel_vectors_game.json"),
    ] {
        let root = yu_format::json::parse(evidence_raw(file)).expect("row kernel JSON");
        let luts_val = root.get("luts").and_then(|v| v.as_object()).expect("luts object");
        let mut luts = std::collections::BTreeMap::new();
        for (k, v) in luts_val {
            let arr = v.as_array().unwrap();
            let lut: [i32; 256] = std::array::from_fn(|i| arr[i].as_f64().unwrap() as i32);
            luts.insert(k.clone(), lut);
        }
        let cases = root.get("masked").and_then(|v| v.as_array()).expect("masked cases");
        assert_eq!(cases.len(), 6_840, "expected full masked vector set in {file}");
        let mut checked_rows = 0usize;
        let mut bad_by_mode: std::collections::BTreeMap<(String, u8), (usize, usize, Option<String>)> =
            std::collections::BTreeMap::new();
        for case in cases {
            let job = case.get("job").and_then(|v| v.as_str()).unwrap().to_string();
            let mode_code = case.get("mode").and_then(|v| v.as_u64()).unwrap() as u8;
            let a = case.get("a").and_then(|v| v.as_u64()).unwrap() as i64 as i32;
            let t = case.get("t").and_then(|v| v.as_u64()).unwrap() as i64 as i32;
            let ta = case.get("ta").and_then(|v| v.as_u64()).unwrap() as i64 as i32;
            let lut = &luts[case.get("lut_key").and_then(|v| v.as_str()).unwrap()];
            let dst_rows = case.get("dst").and_then(|v| v.as_array()).unwrap();
            let src_rows = case.get("src").and_then(|v| v.as_array()).unwrap();
            let mask_rows = case.get("mask").and_then(|v| v.as_array()).unwrap();
            let out_rows = case.get("out").and_then(|v| v.as_array()).unwrap();
            let mut st = MmxRowState::default();
            for r in 0..dst_rows.len() {
                let mut dst = decode_hex(dst_rows[r].as_str().unwrap());
                let src = decode_hex(src_rows[r].as_str().unwrap());
                let mask = decode_hex(mask_rows[r].as_str().unwrap());
                let want = decode_hex(out_rows[r].as_str().unwrap());
                let params = yu_gfx::surface::engine_row::MaskedRowParams {
                    job68: job == "0x68",
                    layer_a: a,
                    t,
                    ta,
                    mode_code,
                    lut: *lut,
                };
                blend_masked_engine_row(&params, &mut dst, &src, &mask, &mut st);
                checked_rows += 1;
                let e = bad_by_mode.entry((job.clone(), mode_code)).or_insert((0, 0, None));
                e.1 += 1;
                if dst != want {
                    e.0 += 1;
                    if e.2.is_none() {
                        let idx: Vec<usize> = (0..dst.len()).filter(|&i| dst[i] != want[i]).collect();
                        e.2 = Some(format!(
                            "a={a} t={t} ta={ta} wb={} off={:?} r={r} lut={:?} in_dst={:?} src={:?} mask={:?} got={dst:?} want={want:?} diff={idx:?}",
                            dst_rows.len(),
                            case.get("dst_offset"),
                            case.get("lut_key").and_then(|v| v.as_str()),
                            &dst[..8],
                            &src[..16.min(src.len())],
                            &mask[..16.min(mask.len())]
                        ));
                    }
                }
            }
        }
        eprintln!("=== masked {build:?} ===");
        let mut total_bad = 0;
        for ((job, mode), (bad, total, sample)) in &bad_by_mode {
            if *bad > 0 {
                total_bad += *bad;
                eprintln!(
                    "  {job} mode {mode:2}: bad {bad:4}/{total:4} {}",
                    sample.as_deref().unwrap_or("")
                );
            }
        }
        assert_eq!(total_bad, 0, "{build:?} masked rows must match 100%");
        assert_eq!(checked_rows, 13_680, "{file} total masked rows checked");
    }
}

#[test]
fn unmasked_engine_row_matches_vectors() {
    for (build, file) in [
        (KernelBuild::Sdk, "row_kernel_vectors.json"),
        (KernelBuild::Game, "row_kernel_vectors_game.json"),
    ] {
        let root = yu_format::json::parse(evidence_raw(file)).expect("row kernel JSON");
        let cases = root.get("unmasked").and_then(|v| v.as_array()).expect("unmasked cases");
        assert_eq!(cases.len(), 6_840, "expected full unmasked vector set in {file}");
        let mut checked_rows = 0usize;
        let mut bad_by_mode: std::collections::BTreeMap<(String, u8), (usize, usize, Option<String>)> =
            std::collections::BTreeMap::new();
        for case in cases {
            let job = case.get("job").and_then(|v| v.as_str()).unwrap().to_string();
            let mode_code = case.get("mode").and_then(|v| v.as_u64()).unwrap() as u8;
            let a = case.get("a").and_then(|v| v.as_u64()).unwrap() as i64 as i32;
            let offset = case.get("dst_offset").and_then(|v| v.as_u64()).unwrap() as usize;
            let dst_rows = case.get("dst").and_then(|v| v.as_array()).unwrap();
            let src_rows = case.get("src").and_then(|v| v.as_array()).unwrap();
            let out_rows = case.get("out").and_then(|v| v.as_array()).unwrap();
            let mut st = MmxRowState::default();
            for r in 0..dst_rows.len() {
                let mut dst = decode_hex(dst_rows[r].as_str().unwrap());
                let src = decode_hex(src_rows[r].as_str().unwrap());
                let want = decode_hex(out_rows[r].as_str().unwrap());
                let params = yu_gfx::surface::engine_row::UnmaskedRowParams {
                    mode_code,
                    job67: job == "0x67",
                    layer_a: a,
                    build,
                };
                blend_unmasked_engine_row(&params, &mut dst, &src, offset, &mut st);
                checked_rows += 1;
                let e = bad_by_mode.entry((job.clone(), mode_code)).or_insert((0, 0, None));
                e.1 += 1;
                if dst != want {
                    e.0 += 1;
                    if e.2.is_none() {
                        let idx: Vec<usize> = (0..dst.len()).filter(|&i| dst[i] != want[i]).collect();
                        e.2 = Some(format!(
                            "a={a} off={offset} wb={} r={r} got={dst:?} want={want:?} diff={idx:?}",
                            dst_rows.len()
                        ));
                    }
                }
            }
        }
        let mut total_bad = 0;
        for ((_, _), (bad, _, _)) in &bad_by_mode {
            total_bad += *bad;
        }
        assert_eq!(total_bad, 0, "{build:?} unmasked rows must match 100%");
        assert_eq!(checked_rows, 13_680, "{file} total unmasked rows checked");
    }
}

#[test]
fn masked_row_kernel_matches_p0_transition_mask_vectors_and_lut_samples() {
    use yu_gfx::surface::engine_row::MaskedRowParams;
    use yu_gfx::surface::engine_row::MmxRowState;
    use yu_gfx::surface::engine_row::blend_masked_engine_row;
    use yu_gfx::surface::engine_row::mask_transition_lut;

    let root = yu_test_support::evidence_json!("p0_transition_mask_vectors.json");
    let lut_group = root.get("lut_and_polarity").unwrap().get("total_lut_entries_verified");
    assert_eq!(lut_group.and_then(|v| v.as_u64()), Some(17_920));
    let samples = root
        .get("lut_and_polarity")
        .unwrap()
        .get("samples")
        .unwrap()
        .as_object()
        .unwrap();
    let mut lut_sample_groups = 0usize;
    for (key, val) in samples {
        let Some(want) = val.get("lut_samples_0_64_128_255").and_then(|v| v.as_array()) else {
            continue;
        };
        lut_sample_groups += 1;
        let rest = key.strip_prefix('t').unwrap();
        let (t_s, rest) = rest.split_once("_ta").unwrap();
        let (ta_s, a_s) = rest.split_once("_a").unwrap();
        let t: i32 = t_s.parse().unwrap();
        let ta: i32 = ta_s.parse().unwrap();
        let a: i32 = a_s.parse().unwrap();
        let lut = mask_transition_lut(t, ta, a);
        for (idx, m) in [0usize, 64, 128, 255].iter().enumerate() {
            let exp = want[idx].as_f64().unwrap() as i64 as i32;
            assert_eq!(lut[*m], exp, "{key} m={m}");
        }
        let px_want = val.get("pixels_b_0_64_128_255").unwrap().as_array().unwrap();
        let dst4: Vec<u8> = [20, 40, 60, 255].repeat(4);
        let src = [220, 200, 180, 255].repeat(4);
        let mut mask4 = Vec::with_capacity(16);
        for m in [0u8, 64, 128, 255] {
            mask4.extend_from_slice(&[m, 0, 255 - m, 255]);
        }
        let mut got = dst4;
        let mut st = MmxRowState::default();
        let mp = MaskedRowParams::new(t, ta, a, false, 0);
        blend_masked_engine_row(&mp, &mut got, &src, &mask4, &mut st);
        for (idx, w) in px_want.iter().enumerate() {
            let exp_px: Vec<u8> = w
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_u64().unwrap() as u8)
                .collect();
            assert_eq!(got[idx * 4..idx * 4 + 4], exp_px[..], "{key} pixel {idx}");
        }
    }
    assert_eq!(lut_sample_groups, 7);

    let edges = root.get("kernel_edges").unwrap().as_object().unwrap();
    assert_eq!(edges.len(), 6);
    for (key, val) in edges {
        let params_j = val.get("params").unwrap();
        let t = params_j.get("progress").unwrap().as_u64().unwrap() as i32;
        let ta = params_j.get("softness").unwrap().as_u64().unwrap() as i32;
        let a = params_j.get("layer_a").unwrap().as_u64().unwrap() as i32;
        let flag7e = params_j.get("flag7e").unwrap().as_u64().unwrap() != 0;
        let job = val.get("job").unwrap().as_str().unwrap();
        assert_eq!(job == "0x68", flag7e, "{key} job/flag7e consistency");

        let flatten4 = |name: &str| -> Vec<u8> {
            let px: Vec<u8> = val
                .get(name)
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_u64().unwrap() as u8)
                .collect();
            px.repeat(4)
        };
        let mask_arr = val.get("mask").unwrap().as_array().unwrap();
        let mut mask_bytes = Vec::new();
        for px in mask_arr {
            for ch in px.as_array().unwrap() {
                mask_bytes.push(ch.as_u64().unwrap() as u8);
            }
        }
        let w_bytes = mask_bytes.len();
        let mut dst = flatten4("dst");
        let src = flatten4("src");
        let mut st = MmxRowState::default();
        let p = MaskedRowParams::new(t, ta, a, flag7e, 0);
        blend_masked_engine_row(&p, &mut dst, &src, &mask_bytes, &mut st);
        assert_eq!(dst.len(), w_bytes, "{key} byte count");
        let exp_flat: Vec<u8> = val
            .get("pixels")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|px| px.as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u8))
            .collect();
        assert_eq!(dst, exp_flat, "{key} blended pixels");
    }
}
