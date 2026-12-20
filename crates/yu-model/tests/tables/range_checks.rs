use yu_model::tables::ParamKind;
use yu_model::tables::keyword_range_check;
use yu_test_support::evidence_json;
use yu_test_support::repo_json;

#[test]
fn param_decl_flag_and_checker_match_ysc_keyword_table() {
    let json = evidence_json!("p3_decoder_table_vectors.json");
    let cmds = json.get("commands").and_then(|v| v.as_array()).expect("commands");
    assert_eq!(cmds.len(), 104);
    for cmd in cmds {
        let name = cmd.get("name").and_then(|v| v.as_str()).unwrap();
        let kw = cmd.get("kw").and_then(|v| v.as_array()).unwrap();
        for entry in kw {
            let tuple = entry.as_array().unwrap();
            let kw_name = tuple[0].as_str().unwrap();
            let flag = tuple[1].as_f64().unwrap() as u8;
            let kind = tuple[2].as_f64().unwrap() as u8;
            assert_eq!(
                ParamKind::from_code(flag) == ParamKind::String,
                flag == 1,
                "{name} {kw_name} flag {flag}"
            );
            assert!(kind <= 28, "unexpected range kind {kind}");
        }
    }
}

#[test]
fn keyword_range_checks_match_all_195_recorded_range_probes() {
    for file in ["p3_decoder_table_vectors.json", "p3_decoder_table_vectors_game.json"] {
        let json = if file.contains("_game") {
            evidence_json!("p3_decoder_table_vectors_game.json")
        } else {
            evidence_json!("p3_decoder_table_vectors.json")
        };
        let cmds = json.get("commands").and_then(|v| v.as_array()).unwrap();
        let mut probe_count = 0usize;
        for cmd in cmds {
            let cmd_name = cmd.get("name").and_then(|v| v.as_str()).unwrap();
            let empty = std::collections::BTreeMap::new();
            let range_map = cmd.get("range").and_then(|v| v.as_object()).unwrap_or(&empty);
            for rv in range_map.values() {
                let kind = rv.get("kind").and_then(|v| v.as_f64()).unwrap() as u8;
                for (which, is_fail) in [("low", true), ("high", true)] {
                    if let Some(probe) = rv.get(which) {
                        let value = probe.get("value").and_then(|v| v.as_f64()).unwrap() as i64;
                        let got = keyword_range_check(kind, value, 1024, 768);
                        let expected_err = probe
                            .get("errors")
                            .and_then(|v| v.as_array())
                            .and_then(|a| a.first())
                            .and_then(|v| v.as_f64())
                            .map(|n| n as u32);
                        assert!(is_fail);
                        if let Some(code) = expected_err {
                            assert_eq!(
                                got.map_err(|e| e.error_code),
                                Err(code),
                                "{cmd_name} kind {kind} {which} value {value}"
                            );
                        } else {
                            assert_eq!(
                                got,
                                Ok(()),
                                "{cmd_name} kind {kind} {which} value {value} expected pass"
                            );
                        }
                        probe_count += 1;
                    }
                }
                match kind {
                    1 => assert!(keyword_range_check(1, 0, 1024, 768).is_ok()),
                    2 => assert!(keyword_range_check(2, 1, 1024, 768).is_ok()),
                    3..=23 => {
                        let lo = yu_model::tables::RANGE_MIN[usize::from(kind)];
                        let hi = yu_model::tables::RANGE_MAX[usize::from(kind)];
                        assert!(keyword_range_check(kind, lo, 1024, 768).is_ok(), "{cmd_name} min {lo}");
                        assert!(keyword_range_check(kind, hi, 1024, 768).is_ok(), "{cmd_name} max {hi}");
                        assert_eq!(
                            keyword_range_check(kind, 0x1_0000_0000i64 + lo, 1024, 768),
                            Ok(()),
                            "{cmd_name} kind {kind} wraps to low 32 bits (§4.1)"
                        );
                    }
                    24 => {
                        assert!(keyword_range_check(24, 0x00ff_ffff, 1024, 768).is_ok());
                        assert!(
                            keyword_range_check(24, -1, 1024, 768).is_ok(),
                            "kind 24 wraps -1 + 1 to 0"
                        );
                        assert!(keyword_range_check(24, -2, 1024, 768).is_err());
                    }
                    25 => assert!(keyword_range_check(25, 0x00ff_ffff, 1024, 768).is_ok()),
                    28 => assert!(keyword_range_check(28, 3, 1024, 768).is_ok()),
                    _ => {}
                }
            }
        }
        assert_eq!(
            probe_count, 360,
            "{file}: 195 range entries yield 360 boundary failure probes"
        );
    }
}

#[test]
fn p0_arg_range_recorded_cases_match_engine_codes_where_decoder_rejects() {
    let json = repo_json!("/reverse/evidence/p0_arg_range_vectors.json");
    let commands = json.get("commands").and_then(|v| v.as_object()).unwrap();
    let explicit_codes = [
        ("WAIT FRAME=-1", Some(101_010)),
        ("DIALOG DEFBUTTON=1", None),
        ("DIALOG DEFBUTTON=0", Some(101_000)),
        ("DIALOG DEFBUTTON=4", Some(101_000)),
        ("DIALOG ICON=5", Some(101_000)),
        ("DIALOG INPUTLIMIT=257", Some(101_000)),
        ("FONT COLOR=16777216", Some(101_030)),
        ("FONT COLOR2=16777216", Some(101_020)),
        ("WINDOW NO=4", Some(101_210)),
        ("WINDOW NO=-1", Some(101_220)),
    ];
    for (label, expected) in explicit_codes {
        let row = commands
            .get(label)
            .unwrap_or_else(|| panic!("missing recorded case `{label}` in p0_arg_range_vectors.json"));
        let errors = row.get("errors").and_then(|v| v.as_array()).unwrap();
        let recorded_first = errors
            .first()
            .and_then(|e| e.as_str())
            .and_then(|s| u32::from_str_radix(s.trim_start_matches("0x"), 16).ok());
        assert_eq!(recorded_first, expected, "recorded `{label}` errors {errors:?}");
        if let (Some(code), Some(kind_val)) = (expected, label.split_once('=').and_then(|(_, v)| v.parse::<i64>().ok()))
        {
            let kind = match label.split_once('=').unwrap().0 {
                "WAIT FRAME" => 1,
                "DIALOG DEFBUTTON" => 6,
                "DIALOG ICON" => 7,
                "DIALOG INPUTLIMIT" => 12,
                "FONT COLOR" => 25,
                "FONT COLOR2" => 24,
                "WINDOW NO" => 28,
                _ => unreachable!(),
            };
            assert_eq!(
                keyword_range_check(kind, kind_val, 1024, 768).map_err(|e| e.error_code),
                Err(code)
            );
        }
    }
}
