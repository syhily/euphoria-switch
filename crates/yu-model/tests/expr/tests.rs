use yu_model::expr::*;
use yu_model::value::{Value, VarRef, VarSpace};
use yu_test_support::evidence;
struct Fixed {
    scalar: Value,
    array: Vec<Value>,
}

impl VarAccess for Fixed {
    fn read(&mut self, var: VarRef, idx: &[i64]) -> Result<Value, yu_diag::Diag> {
        if idx.is_empty() {
            let _ = var;
            Ok(self.scalar.clone())
        } else {
            Ok(self
                .array
                .get(idx[0] as usize)
                .cloned()
                .unwrap_or(Value::Int(0)))
        }
    }
}

fn ev(window: &[u8]) -> Result<Value, yu_diag::Diag> {
    let mut acc = Fixed {
        scalar: Value::Int(5),
        array: vec![Value::Int(10), Value::Int(20)],
    };
    Evaluator::new(&mut acc).eval_value(window)
}

#[test]
fn arithmetic_matches_manual_examples() {
    let mut w = vec![0x48, 3, 0, 0x40, 0x10, 0x00];
    w.extend_from_slice(&[0x42, 1, 0, 2, 0x2a, 0, 0, 0x42, 1, 0, 1, 0x2b, 0, 0]);
    assert_eq!(ev(&w).unwrap(), Value::Int(11));
}

#[test]
fn int_flavor_truncates_float_literals_and_uses_i64_division() {
    let mut w = vec![0x42, 1, 0, 8, 0x42, 1, 0, 2, 0x2a, 0, 0];
    w.extend_from_slice(&[0x46, 8, 0]);
    w.extend_from_slice(&16.666666666666668f64.to_bits().to_le_bytes());
    w.push(0x2f);
    w.extend_from_slice(&[0, 0]);

    let mut acc = Fixed {
        scalar: Value::Int(8),
        array: Vec::new(),
    };
    let int = Evaluator::new(&mut acc)
        .with_int_flavor()
        .eval_value(&w)
        .expect("int flavor");
    assert_eq!(int, Value::Int(1), "16 / trunc(16.6667) = 1");

    let mut acc = Fixed {
        scalar: Value::Int(8),
        array: Vec::new(),
    };
    let float = Evaluator::new(&mut acc).eval_value(&w).expect("auto");
    assert!(
        matches!(float, Value::Float(v) if (v - 16.0 / 16.666666666666668).abs() < 1e-12),
        "reference: the float coefficient is 0.96, not 1; got {float:?}"
    );
}

#[test]
fn game_build_float_evaluator_and_rotation_kernel_match_the_sdk_under_every_control_word() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("p0_fpcw_vectors.flat.tsv");
    let game = evidence!("p0_fpcw_game.flat.tsv");
    let mut compared = 0;
    for (path, value) in &game {
        if path.starts_with("game_euphoriaHD_exe.expression_evaluator.")
            || path.starts_with("game_euphoriaHD_exe.rotation_kernel_4x4_45.")
        {
            let sdk_path = path.replace("game_euphoriaHD_exe.", "dynamic.");
            assert_eq!(get(&sdk, &sdk_path), value, "{path}");
            compared += 1;
        }
    }
    let sdk_leaves = sdk
        .iter()
        .filter(|(p, _)| {
            p.starts_with("dynamic.expression_evaluator.")
                || p.starts_with("dynamic.rotation_kernel_4x4_45.")
        })
        .count();
    assert_eq!(compared, sdk_leaves);
    let diff = evidence!("p0_fpcw_game_diff.flat.tsv");
    assert_eq!(get(&diff, "expression_evaluator.identical"), "true");
    assert_eq!(get(&diff, "rotation_kernel_4x4_45.identical"), "true");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(
        get(&diff, "twins.float_evaluator"),
        get(&check, "evaluators.0x7e064c.game")
    );
    assert_eq!(
        get(&diff, "twins.rotation_kernel"),
        get(&check, "code.rotation.harness")
    );
}

#[test]
fn float_packets_match_the_real_evaluator_under_the_crt_control_word() {
    use yu_test_support::evidence::get;
    let evidence = evidence!("p0_fpcw_vectors.flat.tsv");
    for key in [
        "harness_fpcw",
        "dynamic.crt_fp_initializer_from_reset_word.fpcw_canonical",
        "dynamic.game_crt_fp_initializer_from_reset_word.fpcw_canonical",
    ] {
        assert_eq!(get(&evidence, key).trim_matches('"'), "0x27f", "{key}");
    }
    let cases: [(&str, f64, u8, f64); 6] = [
        ("0.1+0.2", 0.1, 0x2b, 0.2),
        ("123456789.0*1.0", 123456789.0, 0x2a, 1.0),
        ("1.0/3.0", 1.0, 0x2f, 3.0),
        ("-7.9-2.9", -7.9, 0x2d, 2.9),
        ("0.1*0.2", 0.1, 0x2a, 0.2),
        ("123456789.0+1.0", 123456789.0, 0x2b, 1.0),
    ];
    for word in ["crt_word_0x027f", "library_word_0x037f", "ieee_double"] {
        for (name, a, op, b) in cases {
            let mut w = vec![0x46, 8, 0];
            w.extend_from_slice(&a.to_bits().to_le_bytes());
            w.extend_from_slice(&[0x46, 8, 0]);
            w.extend_from_slice(&b.to_bits().to_le_bytes());
            w.extend_from_slice(&[op, 1, 0, 0]);
            let Value::Float(got) = ev(&w).unwrap() else {
                panic!("{name} must stay float");
            };
            let expected: f64 = get(
                &evidence,
                &format!("dynamic.expression_evaluator.{word}.{name}"),
            )
            .trim_matches('"')
            .parse()
            .unwrap();
            assert_eq!(got.to_bits(), expected.to_bits(), "{word} {name}");
        }
    }
    let lossy: f64 = get(
        &evidence,
        "dynamic.expression_evaluator.unicorn_reset_word_0x0000.123456789.0*1.0",
    )
    .trim_matches('"')
    .parse()
    .unwrap();
    assert_eq!(lossy, 123456792.0, "the 24-bit reset word rounds 123456789");
}

#[test]
fn string_concat_and_compare() {
    let mut w = vec![0x4d, 5, 0, b'"', b'A', b'B', b'C', b'"'];
    w.extend_from_slice(&[0x4d, 6, 0, b'"', b'.', b'B', b'M', b'P', b'"', 0x2b, 0, 0]);
    assert_eq!(ev(&w).unwrap(), Value::Str(b"ABC.BMP".to_vec()));
}

#[test]
fn array_load_uses_reference_and_index() {
    let w = [0x56, 3, 0, 0x40, 0x10, 0x00, 0x42, 1, 0, 1, 0x29, 1, 0, 0];
    assert_eq!(ev(&w).unwrap(), Value::Int(20));
}

#[test]
fn literal_widths() {
    assert_eq!(ev(&[0x42, 1, 0, 0xff]).unwrap(), Value::Int(-1));
    assert_eq!(ev(&[0x57, 2, 0, 0xff, 0xff]).unwrap(), Value::Int(-1));
    assert_eq!(
        ev(&[0x49, 4, 0, 0x00, 0x00, 0x00, 0x80]).unwrap(),
        Value::Int(-2147483648)
    );
}

#[test]
fn malformed_record_is_error() {
    assert!(ev(&[0x42, 5, 0, 1]).is_err());
}

#[test]
fn lvalue_plan_matches_hot_array_assignment() {
    let raw = [
        0x56, 3, 0, 0x40, 0x0f, 0x05, 0x48, 3, 0, 0x40, 0x85, 0x05, 0x42, 1, 0, 1, 0x2d, 0, 0,
        0x2c, 0, 0, 0x48, 3, 0, 0x40, 0x30, 0, 0x29, 1, 0, 0,
    ];
    let instrs = decode(&raw).expect("decode");
    let plan = lvalue_plan(&instrs).expect("plan");
    assert_eq!(
        plan.indices,
        vec![
            IndexExpr::VarOpConst {
                var: VarRef {
                    space: VarSpace::from_prefix(0x40),
                    id: 0x0585,
                },
                op: 0x2d,
                value: 1,
            },
            IndexExpr::Var(VarRef {
                space: VarSpace::from_prefix(0x40),
                id: 0x0030,
            }),
        ]
    );

    let fixed = Fixed {
        scalar: Value::Int(5),
        array: Vec::new(),
    };
    let mut access = fixed;
    let mut eval = Evaluator::new(&mut access);
    let lv = eval.eval_lvalue_plan(&plan).expect("eval plan");
    let mut generic = Vec::new();
    let lv_generic = eval
        .eval_lvalue_instrs_with(&instrs, &mut generic)
        .expect("eval generic");
    assert_eq!(lv, lv_generic);
    assert_eq!(lv.indices.as_slice(), &[4, 5]);
}

#[test]
fn lvalue_plan_falls_back_on_reference_index() {
    let raw = [
        0x56, 3, 0, 0x40, 0x10, 0x00, 0x56, 3, 0, 0x40, 0x11, 0x00, 0x29, 1, 0, 0,
    ];
    let instrs = decode(&raw).expect("decode");
    assert!(lvalue_plan(&instrs).is_none());
}

#[test]
fn string_literal_tolerates_stale_operand_len() {
    let raw = [0x4d, 0x0c, 0x00, 0x22, b'a', 0x22];
    let instrs = decode(&raw).expect("stale len accepted");
    assert_eq!(instrs.len(), 1);
    assert_eq!(instrs[0].op, 0x4d);
    assert_eq!(instrs[0].payload, b"\"a\"");
    assert_eq!(
        decode_string_literal(&instrs[0].payload).unwrap(),
        b"a".to_vec()
    );
}

#[test]
fn string_literal_still_requires_terminator_in_window() {
    let raw = [0x4d, 0x0c, 0x00, 0x22, b'a'];
    assert!(decode(&raw).is_err());
}

#[test]
fn string_literal_scans_lead_bytes_with_active_codec() {
    let raw = [0x22, 0xa1, 0x69, 0xc5, 0x40, 0xa4, 0x68, 0xa1, 0x6a, 0x22];
    let out = decode_string_literal_with(&raw, yu_format::Codec::Big5).expect("big5 literal");
    assert_eq!(out, raw[1..9].to_vec());
}

#[test]
fn lead_followed_by_term_is_single_byte_not_a_pair() {
    let raw = [0x22, 0xde, 0x22];
    let out =
        decode_string_literal_with(&raw, yu_format::Codec::Big5).expect("the delimiter must close");
    assert_eq!(out, vec![0xde]);

    let raw = [0x22, 0xc5, 0x40, 0x22];
    let out = decode_string_literal_with(&raw, yu_format::Codec::Big5).expect("valid pair");
    assert_eq!(out, vec![0xc5, 0x40]);
}

#[test]
fn scan_literal_term_stops_at_quote_after_invalid_trail() {
    let window = [0x22u8, 0xde, 0x22];
    let found = scan_literal_term(&window, &[], 1, 0x22, window.len(), yu_format::Codec::Big5);
    assert_eq!(found, Some(2));

    let window = [0x22u8, 0xc5, 0x40, 0x22];
    let found = scan_literal_term(&window, &[], 1, 0x22, window.len(), yu_format::Codec::Big5);
    assert_eq!(found, Some(3));

    let window = [0x22u8, 0x5c, 0x22, 0x5c, 0x22, 0x22];
    let found = scan_literal_term(&window, &[], 1, 0x22, window.len(), yu_format::Codec::Big5);
    assert_eq!(found, Some(5));
}

#[test]
fn terminator_wins_over_escape_backslash() {
    let raw = [0x22u8, 0x5c, 0x22];
    let out = decode_string_literal_with(&raw, yu_format::Codec::Big5).expect("backslash literal");
    assert_eq!(out, vec![0x5c]);
    let out = decode_string_literal_with(&raw, yu_format::Codec::Cp932).expect("cp932 too");
    assert_eq!(out, vec![0x5c]);

    let raw = [0x22u8, 0x5c, 0x22, 0x22];
    let out = decode_string_literal_with(&raw, yu_format::Codec::Big5).expect("escaped quote");
    assert_eq!(out, vec![0x22]);
    let raw = [0x22u8, 0x5c, 0x22, 0x5c, 0x22, 0x22];
    let out = decode_string_literal_with(&raw, yu_format::Codec::Big5).expect("two escaped quotes");
    assert_eq!(out, vec![0x22, 0x22]);

    let raw = b"\"a\\nb\"";
    let out = decode_string_literal_with(raw, yu_format::Codec::Cp932).expect("newline escape");
    assert_eq!(out, vec![b'a', 0x0a, b'b']);
}

#[test]
fn simple_expr_matches_generic_for_var_compare() {
    let raw = [0x48, 3, 0, 0x40, 0x10, 0x00, 0x42, 1, 0, 5, 0x3c, 0, 0];
    let instrs = decode(&raw).expect("decode");
    let plan = simple_expr(&instrs).expect("plan");
    let mut fixed = Fixed {
        scalar: Value::Int(3),
        array: Vec::new(),
    };
    let mut eval = Evaluator::new(&mut fixed);
    let simplified = eval.eval_simple(&plan).expect("simple");
    let generic = eval
        .eval_value_instrs(&instrs, &mut Vec::new())
        .expect("generic");
    assert_eq!(simplified, generic);
    assert_eq!(simplified, Value::Int(1));
}
