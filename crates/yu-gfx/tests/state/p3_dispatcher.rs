use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::event::VmEvent;
use yu_test_support::evidence;
use yu_test_support::evidence::get;
use yu_test_support::evidence::int;
use yu_test_support::evidence::ints;
use yu_test_support::evidence::nested_u8;

use crate::p3_support::CGACT_KEYWORDS;
use crate::p3_support::bgra;
use crate::p3_support::parse_command;
use crate::p3_support::setup_dispatch_state;

fn expected_case_action(case: &str) -> &'static str {
    match case {
        "akarusa" => "AKARUSA",
        "blur" => "BLUR",
        "blur2" => "BLUR2",
        "blur3" => "BLUR3",
        "blur4" => "BLUR4",
        "diffusion" => "DIFFUSION",
        "horizontal" => "HORIZONTAL",
        "meido" => "MEIDO",
        "mono" => "MONO",
        "mosaic" => "MOSAIC",
        "raster" => "RASTER",
        "raster2" => "RASTER2",
        "raster3" => "RASTER3",
        "reverse" => "REVERSE",
        "saido" => "SAIDO",
        "vertical" => "VERTICAL",
        "sepia" => "SEPIA",
        "whirlpool" => "WHIRLPOOL",
        "rectpaint" => "RECTPAINT",
        "rectpaint2" => "RECTPAINT2",
        "rectpaint3" => "RECTPAINT3",
        "copy2" | "copy2_region" | "copy2_region_4x2" => "COPY2",
        "copy" => "COPY",
        "alloc_4x2" | "alloc_2x4" => "AKARUSA",
        other => panic!("unknown dispatcher case {other}"),
    }
}

fn expected_dispatch_op(case: &str) -> i64 {
    match case {
        "akarusa" => 1,
        "blur" => 2,
        "blur2" => 3,
        "blur3" => 4,
        "blur4" => 5,
        "diffusion" => 8,
        "horizontal" => 9,
        "meido" => 10,
        "mono" => 0x11,
        "mosaic" => 0x12,
        "raster" => 0x13,
        "raster2" => 0x14,
        "raster3" => 0x15,
        "reverse" => 0x19,
        "saido" => 0x1b,
        "vertical" => 0x23,
        "sepia" => 0x24,
        "whirlpool" => 0x25,
        "rectpaint" | "rectpaint2" | "rectpaint3" => 0x16,
        "copy2" | "copy2_region" | "copy2_region_4x2" => 7,
        "copy" => 6,
        "alloc_4x2" | "alloc_2x4" => 1,
        other => panic!("unknown dispatcher case {other}"),
    }
}

#[test]
fn p3_dispatcher_vectors_match_0474_dispatcher() {
    let evidence = evidence!("p3_dispatcher_vectors.flat.tsv");
    let cases: std::collections::BTreeSet<String> = evidence
        .iter()
        .filter_map(|(path, _)| path.split_once('.'))
        .map(|(name, _)| name.to_string())
        .collect();
    assert_eq!(cases.len(), 27);
    let slots: std::collections::BTreeMap<&str, u8> = CGACT_KEYWORDS
        .split(' ')
        .enumerate()
        .map(|(i, s)| (s, i as u8))
        .collect();
    let mut in_place = 0;
    let mut replaced = 0;
    for case in &cases {
        let base = case.as_str();
        assert_eq!(int(get(&evidence, &format!("{base}.ret"))), 0, "{case}");
        assert_eq!(get(&evidence, &format!("{base}.errors")), "[]", "{case}");
        assert_eq!(
            int(get(&evidence, &format!("{base}.dispatch.op"))),
            expected_dispatch_op(case),
            "{case}: dispatcher op"
        );
        let command = get(&evidence, &format!("{base}.command")).trim_matches('"').to_string();
        let args = parse_command(&command);
        let kw = expected_case_action(case);
        assert!(args.iter().any(|(k, _)| k == kw), "{case}: {command}");
        if kw.starts_with("RECTPAINT") {
            let mode = match kw {
                "RECTPAINT" => 1,
                "RECTPAINT2" => 2,
                _ => 3,
            };
            assert_eq!(
                int(get(&evidence, &format!("{base}.dispatch.mode"))),
                mode,
                "{case}: rectpaint mode"
            );
        }
        let flag = int(get(&evidence, &format!("{base}.dispatch.flag")));
        let target = get(&evidence, &format!("{base}.target")).trim_matches('"');
        let source = get(&evidence, &format!("{base}.source")).trim_matches('"');
        if matches!(kw, "COPY" | "COPY2") {
            assert_eq!(flag, 1, "{case}: ID2 present");
            assert_eq!(source, "A");
            assert_eq!(target, "B");
        } else {
            assert_eq!(flag, 0, "{case}: self path");
            assert_eq!(source, "null");
            assert_eq!(target, "A");
        }
        let is_in_place = matches!(kw, "MONO" | "RECTPAINT" | "RECTPAINT2" | "RECTPAINT3");
        if is_in_place {
            in_place += 1;
            assert_eq!(get(&evidence, &format!("{base}.in_place")), "true");
            assert_eq!(get(&evidence, &format!("{base}.allocation_sizes")), "[]");
            assert_eq!(get(&evidence, &format!("{base}.old_buffer_freed")), "false");
            assert_eq!(get(&evidence, &format!("{base}.buffer_replaced")), "false");
            assert_eq!(get(&evidence, &format!("{base}.published_new_buffer")), "false");
            assert_ne!(
                get(&evidence, &format!("{base}.before.pixels")),
                get(&evidence, &format!("{base}.after.pixels")),
                "{case}: in-place write changes pixels"
            );
        } else {
            replaced += 1;
            let sizes = ints(get(&evidence, &format!("{base}.allocation_sizes")));
            assert!(!sizes.is_empty(), "{case}: allocation");
            let w = int(get(&evidence, &format!("{base}.after.w")));
            let h = int(get(&evidence, &format!("{base}.after.h")));
            assert_eq!(sizes[0], 4 * w * h + 4 * w + 4, "{case}: allocation size");
            assert_eq!(get(&evidence, &format!("{base}.in_place")), "false");
            assert_eq!(get(&evidence, &format!("{base}.buffer_replaced")), "true");
            assert_eq!(get(&evidence, &format!("{base}.old_buffer_freed")), "true");
            assert_eq!(get(&evidence, &format!("{base}.published_new_buffer")), "true");
            assert_eq!(
                get(&evidence, &format!("{base}.after.mask")).trim_matches('"'),
                if kw == "COPY2" { "B_mask" } else { "A_mask" },
                "{case}: mask"
            );
            assert_eq!(
                get(&evidence, &format!("{base}.after.fname")).trim_matches('"'),
                if kw == "COPY2" { "B_fname" } else { "A_fname" },
                "{case}: file name"
            );
            if source != "null" {
                let source_pixels = nested_u8(get(&evidence, &format!("{base}.source_after.pixels")));
                let target_pixels = nested_u8(get(&evidence, &format!("{base}.after.pixels")));
                if case.starts_with("copy2_region") {
                    let w = int(get(&evidence, &format!("{base}.after.w")));
                    let h = int(get(&evidence, &format!("{base}.after.h")));
                    assert_eq!(target_pixels.len(), (w * h * 4) as usize);
                    assert_eq!(source_pixels.len(), 64);
                    assert_eq!(int(get(&evidence, &format!("{base}.source_after.w"))), 4);
                } else {
                    assert_eq!(target_pixels, source_pixels, "{case}: source retained");
                }
                assert_eq!(int(get(&evidence, &format!("{base}.source_after.w"))), 4, "{case}");
                assert_eq!(
                    int(get(&evidence, &format!("{base}.after.h"))),
                    if case.starts_with("copy2_region") { 2 } else { 4 },
                    "{case}"
                );
            }
        }

        let (mut st, a, b) = setup_dispatch_state();
        let call_args: Vec<ArgValue> = args
            .iter()
            .map(|(key, value)| {
                let slot = *slots.get(key.as_str()).expect("CGACT keyword");
                ArgValue::new(slot, value.clone())
            })
            .collect();
        st.on_event(
            &(VmEvent::DomainCall {
                frame: 1,
                domain: Domain::Graphics,
                name: "CGACT".into(),
                args: call_args,
                script: None,
                pc: None,
            }),
        );
        if matches!(kw, "COPY" | "COPY2") {
            let actual = st
                .layer_surface(&b)
                .unwrap_or_else(|| panic!("{case}: missing COPY target surface"))
                .to_texture();
            assert_eq!(
                (actual.width, actual.height),
                (
                    int(get(&evidence, &format!("{case}.after.w"))) as u32,
                    int(get(&evidence, &format!("{case}.after.h"))) as u32
                ),
                "{case}: COPY target size"
            );
            assert_eq!(
                bgra(actual.rgba),
                nested_u8(get(&evidence, &format!("{case}.after.pixels"))),
                "{case}: COPY target pixels"
            );
            let source = st.layer_surface(&a).expect("COPY source surface").to_texture();
            assert_eq!(
                bgra(source.rgba),
                nested_u8(get(&evidence, &format!("{case}.source_after.pixels"))),
                "{case}: COPY source preserved"
            );
            assert_eq!(
                (source.width, source.height),
                (
                    int(get(&evidence, &format!("{case}.source_after.w"))) as u32,
                    int(get(&evidence, &format!("{case}.source_after.h"))) as u32
                ),
                "{case}: COPY source size"
            );
        } else if (
            int(get(&evidence, &format!("{case}.before.w"))),
            int(get(&evidence, &format!("{case}.before.h"))),
        ) != (4, 4)
        {
            let actual = st
                .layer_surface(&a)
                .unwrap_or_else(|| panic!("{case}: missing target surface"))
                .to_texture();
            assert_eq!(
                (actual.width, actual.height),
                (4, 4),
                "{case}: the fixture keeps its 4x4 buffer"
            );
        } else {
            let actual = st
                .layer_surface(&a)
                .unwrap_or_else(|| panic!("{case}: missing target surface"))
                .to_texture();
            let expected_w = int(get(&evidence, &format!("{case}.after.w"))) as u32;
            let expected_h = int(get(&evidence, &format!("{case}.after.h"))) as u32;
            assert_eq!(
                (actual.width, actual.height),
                (expected_w, expected_h),
                "{case}: target size"
            );
            if kw.starts_with("BLUR") {
                assert_eq!(bgra(actual.rgba).len(), 64, "{case}: blur keeps the buffer size");
            } else if matches!(kw, "DIFFUSION" | "WHIRLPOOL") {
                assert_eq!(
                    bgra(actual.rgba),
                    nested_u8(get(&evidence, &format!("{case}.before.pixels"))),
                    "{case}: {kw} has no command-time kernel and keeps the pixels"
                );
                assert!(
                    st.diag
                        .diagnostics()
                        .iter()
                        .any(|diag| diag.severity == "Unimplemented"),
                    "{case}: {kw} reports Unimplemented"
                );
            } else {
                let expected = nested_u8(get(&evidence, &format!("{case}.after.pixels")));
                assert_eq!(bgra(actual.rgba), expected, "{case}: target pixels ({kw})");
            }
        }
    }
    assert_eq!(in_place, 4);
    assert_eq!(replaced, 23);
}

#[test]
fn p3_dispatcher_vectors_are_identical_on_the_game_build() {
    let sdk = evidence!("p3_dispatcher_vectors.flat.tsv");
    let game = evidence!("p3_dispatcher_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("p3_dispatcher_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "27");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(get(&diff, "twins.dispatcher"), get(&check, "code.dispatcher.generated"));
    assert_eq!(get(&diff, "twins.rectpaint"), get(&check, "code.rectpaint.generated"));
}
