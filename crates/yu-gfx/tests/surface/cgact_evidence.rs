use yu_format::json::Value;
use yu_gfx::surface::RgbaView;
use yu_gfx::surface::Texture;
use yu_gfx::surface::cgact_filter::CgactBlurKind;
use yu_gfx::surface::cgact_filter::CgactFilterOp;
use yu_gfx::surface::cgact_filter::apply_cgact_filter_rgba;
use yu_gfx::surface::cgact_filter::resize_rgba;
use yu_gfx::surface::merge::apply_merge_at_layers;

fn survey_source_bgra() -> Vec<u8> {
    let mut out = Vec::with_capacity(5 * 4 * 4);
    for y in 0..4i64 {
        for x in 0..5i64 {
            out.extend_from_slice(&[
                (10 + 7 * x + 3 * y) as u8,
                (30 + 5 * x + 11 * y) as u8,
                (50 + 13 * x + 2 * y) as u8,
                (40 + 13 * x + 17 * y) as u8,
            ]);
        }
    }
    out
}

fn full_filter_source_bgra(w: i64, h: i64, f7e: i64) -> Vec<u8> {
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let a = if f7e != 0 { (x * 53 + y * 37) & 255 } else { 255 };
            out.extend_from_slice(&[
                ((17 + x * 23 + y * 7) & 255) as u8,
                ((31 + x * 11 + y * 19) & 255) as u8,
                ((47 + x * 5 + y * 29) & 255) as u8,
                a as u8,
            ]);
        }
    }
    out
}

fn bgra_to_rgba(bgra: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bgra.len());
    for p in bgra.chunks_exact(4) {
        out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
    }
    out
}

struct BgraRgbaView {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

impl RgbaView for BgraRgbaView {
    fn rgba_width(&self) -> u32 {
        self.w
    }
    fn rgba_height(&self) -> u32 {
        self.h
    }
    fn rgba_bytes(&self) -> &[u8] {
        &self.rgba
    }
}

fn check_deterministic_bytes(tag: &str, got_rgba: &[u8], expected_pixels_bgra: &Value, mask_bgra: &Value) -> usize {
    let exp_px = expected_pixels_bgra.as_array().unwrap();
    let pm = mask_bgra.as_array().unwrap();
    assert_eq!(got_rgba.len(), exp_px.len() * 4, "{tag}: byte count");
    assert_eq!(pm.len(), exp_px.len(), "{tag}: pixel_mask pixel count");
    let mut checked = 0usize;
    for (i, m_val) in pm.iter().enumerate() {
        let m_arr = m_val.as_array().unwrap();
        for bgra_ch in 0..4 {
            if m_arr[bgra_ch].as_u64() == Some(1) {
                let rgba_ch = [2, 1, 0, 3][bgra_ch];
                checked += 1;
                let exp_v = exp_px[i].as_array().unwrap()[bgra_ch].as_u64().unwrap() as u8;
                assert_eq!(
                    got_rgba[i * 4 + rgba_ch],
                    exp_v,
                    "{tag}: deterministic byte mismatch at pixel {i} bgra_ch {bgra_ch}"
                );
            }
        }
    }
    checked
}

fn parse_err_code(v: &Value) -> u64 {
    if let Some(n) = v.as_u64() {
        n
    } else if let Some(s) = v.as_str() {
        if let Some(hex_part) = s.strip_prefix("0x") {
            u64::from_str_radix(hex_part, 16).unwrap()
        } else {
            s.parse::<u64>().unwrap()
        }
    } else {
        panic!("invalid error entry: {v:?}")
    }
}

fn survey_op_for(key: &str) -> Option<CgactFilterOp> {
    let parts: Vec<&str> = key.split('.').collect();
    let kw = parts[0];
    let is_sub = parts[1] == "sub";
    Some(match kw {
        "SAIDO" => CgactFilterOp::Saido(200),
        "MEIDO" => CgactFilterOp::Meido(0x806040),
        "SEPIA" => CgactFilterOp::Sepia,
        "AKARUSA" => CgactFilterOp::Akarusa(150),
        "MONO" => CgactFilterOp::Mono(128),
        "MOSAIC" => CgactFilterOp::Mosaic(2),
        "HORIZONTAL" => CgactFilterOp::Horizontal,
        "VERTICAL" => CgactFilterOp::Vertical,
        "REVERSE" => CgactFilterOp::Reverse,
        "RASTER" => CgactFilterOp::Raster {
            sin_amp: 2,
            cos_amp: 0,
            phase: 0,
        },
        "RASTER2" => CgactFilterOp::Raster {
            sin_amp: 0,
            cos_amp: 2,
            phase: 0,
        },
        "RASTER3" => CgactFilterOp::Raster {
            sin_amp: 2,
            cos_amp: 2,
            phase: 0,
        },
        "RECTPAINT" => CgactFilterOp::RectPaint(0x11223344),
        "RECTPAINT2" => CgactFilterOp::RectPaint2(0x80),
        "RECTPAINT3" => CgactFilterOp::RectPaint3(0x11223380),
        "TRIM" => CgactFilterOp::Trim(1),
        "BLUR" if !is_sub => CgactFilterOp::Blur {
            kind: CgactBlurKind::Box,
            set: 2,
            alpha_aware: false,
        },
        "BLUR2" | "BLUR3" | "BLUR4" => return None,
        _ => return None,
    })
}

fn assert_survey_evidence(raw: &str, label: &str) {
    let root = yu_format::json::parse(raw).unwrap();
    assert_eq!(
        root.get("all_rejected_layers_untouched").and_then(|v| v.as_bool()),
        Some(true)
    );
    let region_sub = root.get("region_sub").and_then(|v| v.as_array()).unwrap();
    assert_eq!(region_sub.len(), 4);
    let region = Some((
        region_sub[0].as_u64().unwrap() as i64,
        region_sub[1].as_u64().unwrap() as i64,
        region_sub[2].as_u64().unwrap() as i64,
        region_sub[3].as_u64().unwrap() as i64,
    ));

    let src_bgra = survey_source_bgra();
    let src_rgba = bgra_to_rgba(&src_bgra);
    let init_b_bgra = [9u8, 19, 29, 39].repeat(16);
    let init_b_rgba = bgra_to_rgba(&init_b_bgra);

    let cases = root.get("cases").and_then(|v| v.as_object()).unwrap();
    assert_eq!(cases.len(), 86, "{label}: accepted survey count");
    let mut pixel_checked_cases = 0usize;
    let mut total_det_bytes = 0usize;
    let mut blur_window_cases = 0usize;
    let mut merge_cases = 0usize;
    let mut resize_cases = 0usize;
    for (key, val) in cases {
        assert_eq!(val.get("ret").and_then(|v| v.as_u64()), Some(0), "{label}: {key} ret");
        assert_eq!(val.get("errors").and_then(|v| v.as_array()).map(|a| a.len()), Some(0));
        let layers = val.get("layers").and_then(|v| v.as_object()).unwrap();
        let pms = val.get("pixel_mask").and_then(|v| v.as_object()).unwrap();
        let has_id2 = key.ends_with("id2_1");
        let tgt_name = if has_id2 { "B" } else { "A" };
        let tgt = layers.get(tgt_name).unwrap();
        let tw = tgt.get("w").and_then(|v| v.as_u64()).unwrap() as i64;
        let th = tgt.get("h").and_then(|v| v.as_u64()).unwrap() as i64;
        if has_id2 {
            assert_eq!(layers.get("A").unwrap().get("w").and_then(|v| v.as_u64()), Some(5));
            let a_px = layers.get("A").unwrap().get("pixels").unwrap().as_array().unwrap();
            assert_eq!(a_px.len(), 20);
            for (i, px) in a_px.iter().enumerate() {
                let arr: Vec<u8> = px
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_u64().unwrap() as u8)
                    .collect();
                assert_eq!(
                    arr,
                    &src_bgra[i * 4..i * 4 + 4],
                    "{label}: {key} id2 source A must be untouched"
                );
            }
        }

        if let Some(op) = survey_op_for(key) {
            let region_arg = if key.contains(".sub.") { region } else { None };
            let out = apply_cgact_filter_rgba(&src_rgba, 5, 4, region_arg, op);
            assert_eq!(
                (i64::from(out.width), i64::from(out.height)),
                (tw, th),
                "{label}: {key} output dimensions"
            );
            assert_eq!(out.rgba.len() / 4, tgt.get("pixels").unwrap().as_array().unwrap().len());
            total_det_bytes +=
                check_deterministic_bytes(key, &out.rgba, tgt.get("pixels").unwrap(), pms.get(tgt_name).unwrap());
            pixel_checked_cases += 1;
            let target_f7e = val.get("flag7e").and_then(|f| f.get(tgt_name)).and_then(|v| v.as_u64());
            let exp_f7e = out.flag7e.map_or_else(
                || val.get("flag7e").unwrap().get("A").unwrap().as_u64().unwrap(),
                u64::from,
            );
            assert_eq!(target_f7e, Some(exp_f7e), "{label}: {key} target flag7e");
        } else if key.starts_with("MERGE") {
            assert!(has_id2, "{label}: {key} MERGE only accepted with ID2");
            let mut lower = Texture {
                width: 4,
                height: 4,
                rgba: init_b_rgba.clone(),
            };
            let upper = BgraRgbaView {
                w: 5,
                h: 4,
                rgba: src_rgba.clone(),
            };
            apply_merge_at_layers(
                &mut lower,
                &upper,
                key.starts_with("MERGE2"),
                if key.contains(".sub.") { 1 } else { 0 },
                if key.contains(".sub.") { 1 } else { 0 },
                256,
                256,
            );
            total_det_bytes +=
                check_deterministic_bytes(key, &lower.rgba, tgt.get("pixels").unwrap(), pms.get(tgt_name).unwrap());
            assert_eq!(tw, 4);
            assert_eq!(th, 4);
            let target_f7e = val.get("flag7e").and_then(|f| f.get(tgt_name)).and_then(|v| v.as_u64());
            assert_eq!(target_f7e, Some(1));
            merge_cases += 1;
        } else if key.starts_with("RESIZE") {
            let is_sub = key.contains(".sub.");
            let (dx, dy, dx2, dy2) = if is_sub { (1, 1, 2, 2) } else { (0, 0, 4, 3) };
            let (rgba, rw, rh) = resize_rgba(&src_rgba, 5, 4, dx, dy, dx2, dy2).unwrap();
            assert_eq!((i64::from(rw), i64::from(rh)), (tw, th));
            total_det_bytes +=
                check_deterministic_bytes(key, &rgba, tgt.get("pixels").unwrap(), pms.get(tgt_name).unwrap());
            assert_eq!(
                val.get("flag7e").and_then(|f| f.get(tgt_name)).and_then(|v| v.as_u64()),
                Some(1)
            );
            resize_cases += 1;
        } else {
            let kw = key.split('.').next().unwrap();
            assert!(
                matches!(kw, "BLUR" | "BLUR2" | "BLUR3" | "BLUR4"),
                "{label}: unexpected unmodeled case {key}"
            );
            if key.contains(".sub.") {
                assert_eq!((tw, th), (2, 2), "{label}: {key} sub blur compact dimensions");
            } else {
                assert_eq!((tw, th), (5, 4), "{label}: {key} full blur dimensions");
            }
            let pm_arr = pms.get(tgt_name).and_then(|v| v.as_array()).unwrap();
            assert_eq!(pm_arr.len() as i64, tw * th);
            blur_window_cases += 1;
        }
    }
    assert_eq!(pixel_checked_cases, 64, "{label}: pixel checked survey cases");
    assert_eq!(merge_cases, 4, "{label}: merge checked cases");
    assert_eq!(resize_cases, 4, "{label}: resize checked cases");
    assert_eq!(blur_window_cases, 14, "{label}: blur window cases");
    assert_eq!(pixel_checked_cases + merge_cases + resize_cases + blur_window_cases, 86);
    assert_eq!(total_det_bytes, 5_048, "{label}: verified deterministic survey bytes");

    let rejected = root.get("rejected_cases").and_then(|v| v.as_object()).unwrap();
    assert_eq!(rejected.len(), 6, "{label}: rejected survey count");
    for (key, val) in rejected {
        assert_eq!(val.get("ret").and_then(|v| v.as_f64()).map(|v| v as i64), Some(-1));
        let errs: Vec<u64> = val
            .get("errors")
            .and_then(|v| v.as_array())
            .unwrap()
            .iter()
            .map(parse_err_code)
            .collect();
        let expected_code: u64 = if key.starts_with("MOSAIC.") { 0x18ba3 } else { 0x18bb2 };
        assert_eq!(errs, vec![expected_code], "{label}: {key} errors");
        let unchanged = val.get("unchanged_layers").and_then(|v| v.as_object()).unwrap();
        for (lname, lval) in unchanged {
            let px = lval.get("pixels").and_then(|v| v.as_array()).unwrap();
            if lname == "A" {
                assert_eq!(px.len(), 20);
                for (i, p) in px.iter().enumerate() {
                    assert_eq!(p.as_array().unwrap()[0].as_u64().unwrap() as u8, src_bgra[i * 4]);
                }
            } else {
                assert_eq!(px.len(), 16);
            }
        }
    }
}

#[test]
fn cgact_subregion_survey_evidence_matches_exact_pixel_kernels_sdk() {
    let raw = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../reverse/evidence/cgact_subregion_survey.json"
    ));
    assert_survey_evidence(raw, "sdk");
}

#[test]
fn cgact_subregion_survey_evidence_matches_exact_pixel_kernels_game() {
    let raw = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../reverse/evidence/cgact_subregion_survey_game.json"
    ));
    assert_survey_evidence(raw, "game");
}

#[test]
fn cgact_subregion_survey_two_builds_are_pixel_identical() {
    let sdk = yu_test_support::evidence_json!("cgact_subregion_survey.json");
    let game = yu_test_support::evidence_json!("cgact_subregion_survey_game.json");
    assert_eq!(sdk.get("cases"), game.get("cases"));
    let sr = sdk.get("rejected_cases").and_then(|v| v.as_object()).unwrap();
    let gr = game.get("rejected_cases").and_then(|v| v.as_object()).unwrap();
    assert_eq!(sr.len(), gr.len());
    for (k, sv) in sr {
        let gv = &gr[k];
        assert_eq!(sv.get("ret"), gv.get("ret"));
        assert_eq!(sv.get("unchanged_layers"), gv.get("unchanged_layers"));
        let se: Vec<u64> = sv
            .get("errors")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(parse_err_code)
            .collect();
        let ge: Vec<u64> = gv
            .get("errors")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(parse_err_code)
            .collect();
        assert_eq!(se, ge);
    }
}

fn full_filter_op(c: &Value) -> Option<CgactFilterOp> {
    let kw = c.get("kw").and_then(|v| v.as_str()).unwrap();
    let set = c.get("set").and_then(|v| v.as_u64()).map_or(0, |v| v as i64);
    let set2 = c.get("set2").and_then(|v| v.as_u64()).map_or(0, |v| v as i64);
    let f7e = c.get("f7e").and_then(|v| v.as_u64()).unwrap_or(0) != 0;
    Some(match kw {
        "SAIDO" => CgactFilterOp::Saido(set),
        "MEIDO" => CgactFilterOp::Meido(set),
        "SEPIA" => CgactFilterOp::Sepia,
        "AKARUSA" => CgactFilterOp::Akarusa(set),
        "MONO" => CgactFilterOp::Mono(set),
        "MOSAIC" => CgactFilterOp::Mosaic(set),
        "HORIZONTAL" => CgactFilterOp::Horizontal,
        "VERTICAL" => CgactFilterOp::Vertical,
        "REVERSE" => CgactFilterOp::Reverse,
        "RASTER" => CgactFilterOp::Raster {
            sin_amp: set,
            cos_amp: 0,
            phase: set2,
        },
        "RASTER2" => CgactFilterOp::Raster {
            sin_amp: 0,
            cos_amp: set,
            phase: set2,
        },
        "RASTER3" => CgactFilterOp::Raster {
            sin_amp: set,
            cos_amp: set,
            phase: set2,
        },
        "RECTPAINT" => CgactFilterOp::RectPaint(set),
        "RECTPAINT2" => CgactFilterOp::RectPaint2(set),
        "RECTPAINT3" => CgactFilterOp::RectPaint3(set),
        "TRIM" => CgactFilterOp::Trim(set),
        "BLUR" => CgactFilterOp::Blur {
            kind: CgactBlurKind::Box,
            set,
            alpha_aware: f7e,
        },
        _ => return None,
    })
}

fn assert_full_filter_evidence(raw: &str, label: &str) {
    let root = yu_format::json::parse(raw).unwrap();
    let cases = root.get("cases").and_then(|v| v.as_array()).unwrap();
    assert_eq!(cases.len(), 744, "{label}: total cases");
    let mut accepted_count = 0usize;
    let mut rejected_count = 0usize;
    let mut pixel_exact_cases = 0usize;
    let mut total_det_bytes = 0usize;
    let mut merge_checked_cases = 0usize;
    let mut blur_structural_cases = 0usize;

    for c in cases {
        let tag = c.get("tag").and_then(|v| v.as_str()).unwrap();
        let ret = c.get("ret").and_then(|v| v.as_f64()).unwrap() as i64;
        if ret != 0 {
            rejected_count += 1;
            assert_eq!(ret, -1, "{label}: {tag} rejected return value");
            let kw = c.get("kw").and_then(|v| v.as_str()).unwrap();
            assert!(kw == "MERGE" || kw == "MERGE2", "{label}: unexpected rejected kw {kw}");
            assert_eq!(c.get("id2").and_then(|v| v.as_bool()), Some(false));
            let errs: Vec<u64> = c
                .get("errors")
                .and_then(|v| v.as_array())
                .unwrap()
                .iter()
                .map(parse_err_code)
                .collect();
            assert_eq!(errs, vec![0x18bb2], "{label}: {tag} err");
            continue;
        }
        accepted_count += 1;
        assert_eq!(c.get("errors").and_then(|v| v.as_array()).map(|a| a.len()), Some(0));
        let w = c.get("w").and_then(|v| v.as_u64()).unwrap() as i64;
        let h = c.get("h").and_then(|v| v.as_u64()).unwrap() as i64;
        let f7e = c.get("f7e").and_then(|v| v.as_u64()).unwrap() as i64;
        let has_id2 = c.get("id2").and_then(|v| v.as_bool()).unwrap();
        let tgt_name = if has_id2 { "B" } else { "A" };
        let layers = c.get("layers").and_then(|v| v.as_object()).unwrap();
        let lt = layers.get(tgt_name).unwrap();
        let tw = lt.get("w").and_then(|v| v.as_u64()).unwrap() as i64;
        let th = lt.get("h").and_then(|v| v.as_u64()).unwrap() as i64;
        let pm = c
            .get("pixel_mask")
            .and_then(|v| v.as_object())
            .unwrap()
            .get(tgt_name)
            .unwrap();
        let src_bgra = full_filter_source_bgra(w, h, f7e);
        let src_rgba = bgra_to_rgba(&src_bgra);

        if has_id2 {
            let la = layers.get("A").unwrap();
            assert_eq!(la.get("w").and_then(|v| v.as_u64()), Some(w as u64));
            assert_eq!(la.get("h").and_then(|v| v.as_u64()), Some(h as u64));
            let a_px = la.get("pixels").and_then(|v| v.as_array()).unwrap();
            for (i, p) in a_px.iter().enumerate() {
                let arr: Vec<u8> = p
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_u64().unwrap() as u8)
                    .collect();
                assert_eq!(arr, &src_bgra[i * 4..i * 4 + 4], "{label}: {tag} id2 source A changed");
            }
        }

        let out_f7e = c
            .get("out_flag7e")
            .and_then(|v| v.get(tgt_name))
            .and_then(|v| v.as_u64());
        if let Some(op) = full_filter_op(c) {
            let out = apply_cgact_filter_rgba(&src_rgba, w, h, None, op);
            assert_eq!(
                (i64::from(out.width), i64::from(out.height)),
                (tw, th),
                "{label}: {tag} dims"
            );
            total_det_bytes += check_deterministic_bytes(tag, &out.rgba, lt.get("pixels").unwrap(), pm);
            pixel_exact_cases += 1;
            if let Some(ef) = out.flag7e {
                assert_eq!(out_f7e, Some(u64::from(ef)), "{label}: {tag} target flag7e");
            } else {
                assert_eq!(out_f7e, Some(f7e as u64), "{label}: {tag} source flag7e propagation");
            }
        } else if matches!(c.get("kw").and_then(|v| v.as_str()).unwrap(), "MERGE" | "MERGE2") {
            let merge2 = c.get("kw").and_then(|v| v.as_str()).unwrap() == "MERGE2";
            let init_lower_rgba = bgra_to_rgba(&[9u8, 19, 29, 39].repeat((w + 1) as usize * h as usize));
            let mut lower = Texture {
                width: (w + 1) as u32,
                height: h as u32,
                rgba: init_lower_rgba,
            };
            let upper = BgraRgbaView {
                w: w as u32,
                h: h as u32,
                rgba: src_rgba,
            };
            apply_merge_at_layers(&mut lower, &upper, merge2, 0, 0, 256, 256);
            total_det_bytes += check_deterministic_bytes(tag, &lower.rgba, lt.get("pixels").unwrap(), pm);
            merge_checked_cases += 1;
            assert_eq!(out_f7e, Some(1));
        } else {
            assert!(matches!(
                c.get("kw").and_then(|v| v.as_str()).unwrap(),
                "BLUR2" | "BLUR3" | "BLUR4"
            ));
            assert_eq!((tw, th), (w, h));
            assert_eq!(out_f7e, Some(f7e as u64));
            blur_structural_cases += 1;
        }
    }

    assert_eq!(accepted_count, 736);
    assert_eq!(rejected_count, 8);
    assert_eq!(pixel_exact_cases, 632, "{label}: pixel_exact_cases");
    assert_eq!(merge_checked_cases, 8, "{label}: merge_checked_cases");
    assert_eq!(blur_structural_cases, 96, "{label}: blur_structural_cases");
    assert_eq!(
        pixel_exact_cases + merge_checked_cases + blur_structural_cases,
        accepted_count
    );
    assert_eq!(
        total_det_bytes, 75_696,
        "{label}: verified deterministic full-filter bytes"
    );
}

#[test]
fn cgact_full_filter_vectors_evidence_matches_exact_kernels_sdk() {
    let raw = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../reverse/evidence/cgact_full_filter_vectors.json"
    ));
    assert_full_filter_evidence(raw, "sdk");
}

#[test]
fn cgact_full_filter_vectors_evidence_matches_exact_kernels_game() {
    let raw = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../reverse/evidence/cgact_full_filter_vectors_game.json"
    ));
    assert_full_filter_evidence(raw, "game");
}

#[test]
fn cgact_full_filter_vectors_accepted_pixels_identical_between_builds() {
    let sdk = yu_test_support::evidence_json!("cgact_full_filter_vectors.json");
    let game = yu_test_support::evidence_json!("cgact_full_filter_vectors_game.json");
    let s_cases = sdk.get("cases").and_then(|v| v.as_array()).unwrap();
    let g_cases = game.get("cases").and_then(|v| v.as_array()).unwrap();
    let s_ok: std::collections::BTreeMap<&str, &Value> = s_cases
        .iter()
        .filter(|c| c.get("ret").and_then(|v| v.as_u64()) == Some(0))
        .map(|c| (c.get("tag").and_then(|v| v.as_str()).unwrap(), c))
        .collect();
    let g_ok: std::collections::BTreeMap<&str, &Value> = g_cases
        .iter()
        .filter(|c| c.get("ret").and_then(|v| v.as_u64()) == Some(0))
        .map(|c| (c.get("tag").and_then(|v| v.as_str()).unwrap(), c))
        .collect();
    assert_eq!(s_ok.len(), 736);
    assert_eq!(g_ok.len(), 736);
    for (tag, sc) in &s_ok {
        let gc = g_ok[tag];
        assert_eq!(sc.get("layers"), gc.get("layers"), "tag {tag} layers");
        assert_eq!(sc.get("pixel_mask"), gc.get("pixel_mask"), "tag {tag} pixel_mask");
        assert_eq!(sc.get("out_flag7e"), gc.get("out_flag7e"), "tag {tag} out_flag7e");
    }
}
