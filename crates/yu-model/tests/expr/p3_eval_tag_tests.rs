use std::collections::BTreeSet;
use yu_diag::Boundary;
use yu_model::expr::*;
use yu_model::value::{Value, VarRef};
use yu_model::{code, diag};
use yu_test_support::evidence;
use yu_test_support::evidence::{get, int, ints};

struct EvalStore;

impl VarAccess for EvalStore {
    fn read(&mut self, var: VarRef, indices: &[i64]) -> Result<Value, yu_diag::Diag> {
        let bound = |detail: &str| {
            Err(diag::fatal(
                code::rt::VAR_TYPE,
                Boundary::Script,
                detail.to_string(),
            ))
        };
        let flat = |dims: &[usize], values: &[i64]| -> Result<Value, yu_diag::Diag> {
            if indices.len() != dims.len() {
                return bound("array rank mismatch");
            }
            let mut index = 0usize;
            for (dim, value) in dims.iter().zip(indices) {
                if *value < 0 || *value as usize >= *dim {
                    return bound("array index out of bounds");
                }
                index = index * *dim + *value as usize;
            }
            Ok(Value::Int(values[index]))
        };
        match var.id {
            1100 if indices.is_empty() => Ok(Value::Int(42)),
            1101 => flat(&[3], &[10, 20, 30]),
            1102 if indices.is_empty() => Ok(Value::Float(2.5)),
            1103 if indices.is_empty() => Ok(Value::Str(b"hi".to_vec())),
            1104 => flat(&[2, 3], &[1, 2, 3, 4, 5, 6]),
            1105 if indices.is_empty() => Ok(Value::Str(b"456".to_vec())),
            1106 => flat(&[3], &[1, 2, 0]),
            _ => Err(diag::fatal(
                code::rt::VAR_UNDECLARED,
                Boundary::Script,
                format!("undeclared variable {}", var.id),
            )),
        }
    }
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex byte"))
        .collect()
}

fn eval_int(window: &[u8]) -> Result<Value, yu_diag::Diag> {
    let mut store = EvalStore;
    Evaluator::new(&mut store)
        .with_int_flavor()
        .eval_value(window)
}

fn eval_auto(window: &[u8]) -> Result<Value, yu_diag::Diag> {
    let mut store = EvalStore;
    Evaluator::new(&mut store).eval_value(window)
}

fn string_literal(bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![0x4d];
    out.extend_from_slice(&((bytes.len() + 2) as u16).to_le_bytes());
    out.push(b'"');
    out.extend_from_slice(bytes);
    out.push(b'"');
    out
}

#[test]
fn real_evaluator_tags_match_0474_vectors() {
    let evidence = evidence!("p3_eval_tags_vectors.flat.tsv");
    assert_eq!(int(get(&evidence, "handler_count")), 31);
    let tags = ints(get(&evidence, "handler_tags"));
    let exercised = ints(get(&evidence, "tags_exercised"));
    assert_eq!(tags.len(), 31);
    assert_eq!(exercised, tags);
    assert_eq!(
        tags,
        vec![
            0, 33, 37, 38, 41, 42, 43, 44, 45, 47, 60, 61, 62, 65, 66, 70, 72, 73, 76, 77, 79, 82,
            83, 86, 87, 90, 94, 105, 115, 118, 124
        ]
    );
    let names: BTreeSet<String> = evidence
        .iter()
        .filter_map(|(path, _)| path.strip_prefix("vectors."))
        .filter_map(|rest| rest.split('.').next())
        .map(str::to_string)
        .collect();
    let mut checked = 0usize;
    for name in &names {
        let base = format!("vectors.{name}");
        let kind = get(&evidence, &format!("{base}.kind")).trim_matches('"');
        let errors = ints(get(&evidence, &format!("{base}.errors")));
        if name == "string_concat_4095" || name == "string_concat_4096" {
            let total = if name.ends_with("4095") {
                4095usize
            } else {
                4096
            };
            assert_eq!(
                int(get(&evidence, &format!("{base}.result_length"))) as usize,
                total
            );
            assert_eq!(
                get(&evidence, &format!("{base}.overflowed_slot")),
                if total == 4096 { "true" } else { "false" }
            );
            assert_eq!(
                get(&evidence, &format!("{base}.next_slot_first_byte")),
                if total == 4096 { "0" } else { "66" }
            );
            assert_eq!(
                ints(get(&evidence, &format!("{base}.temp_slot_malloc_bytes"))),
                vec![4096, 4096]
            );
            assert_eq!(
                int(get(&evidence, &format!("{base}.adjacent_temp_slot_bytes"))),
                4096
            );
            let mut window = string_literal(&vec![b'A'; 3000]);
            window.extend_from_slice(&string_literal(&vec![b'B'; total - 3000]));
            window.extend_from_slice(&[0x2b, 0, 0]);
            let Value::Str(result) = eval_auto(&window).expect("string concatenation") else {
                panic!("{name}: concatenation must produce a string");
            };
            assert_eq!(
                result.len(),
                total,
                "{name}: the port keeps the full length"
            );
            assert!(result[..3000].iter().all(|b| *b == b'A'), "{name}");
            assert!(result[3000..].iter().all(|b| *b == b'B'), "{name}");
            checked += 1;
            continue;
        }
        let expr = unhex(get(&evidence, &format!("{base}.expression_hex")).trim_matches('"'));
        if !errors.is_empty() {
            let result = if kind == "int" {
                eval_int(&expr)
            } else {
                eval_auto(&expr)
            };
            assert!(result.is_err(), "{name}: expected engine error {errors:?}");
            checked += 1;
            continue;
        }
        if name == "tag_118_lvalue_ref" {
            let mut store = EvalStore;
            let lvalue = Evaluator::new(&mut store)
                .eval_lvalue(&expr)
                .expect("0x76 is an lvalue variable reference");
            assert_eq!(lvalue.var.id, 1100);
            assert!(lvalue.indices.is_empty());
            checked += 1;
            continue;
        }
        match kind {
            "int" => match eval_int(&expr).unwrap_or_else(|e| panic!("{name}: {e:?}")) {
                Value::Int(v) => {
                    assert_eq!(v, int(get(&evidence, &format!("{base}.result"))), "{name}")
                }
                other => panic!("{name}: expected int, got {other:?}"),
            },
            "float" => match eval_auto(&expr).unwrap_or_else(|e| panic!("{name}: {e:?}")) {
                Value::Float(v) => {
                    let expected =
                        yu_test_support::evidence::float(get(&evidence, &format!("{base}.result")));
                    assert_eq!(v.to_bits(), expected.to_bits(), "{name}");
                }
                other => panic!("{name}: expected float, got {other:?}"),
            },
            "string" => match eval_auto(&expr).unwrap_or_else(|e| panic!("{name}: {e:?}")) {
                Value::Str(v) => {
                    let expected =
                        unhex(get(&evidence, &format!("{base}.result_hex")).trim_matches('"'));
                    assert_eq!(v, expected, "{name}");
                    assert_eq!(
                        v.len(),
                        int(get(&evidence, &format!("{base}.result_length"))) as usize,
                        "{name}"
                    );
                }
                other => panic!("{name}: expected string, got {other:?}"),
            },
            other => panic!("{name}: unknown kind {other}"),
        }
        checked += 1;
    }
    assert_eq!(checked, 63);
}

#[test]
fn int64_and_float_to_int_boundaries_match_evaluator() {
    let evidence = evidence!("p3_eval_tags_vectors.flat.tsv");
    for (name, expected) in [
        ("int64_max_add_1", i64::MIN),
        ("int64_min_sub_1", i64::MAX),
        ("int64_max_mul_2", -2),
        ("int64_min_mul_minus_1", i64::MIN),
        ("unary_neg_int64_min", i64::MIN),
        ("int64_min_div_minus_1", i64::MIN),
        ("int64_min_mod_minus_1", 0),
    ] {
        let base = format!("vectors.{name}");
        let expr = unhex(get(&evidence, &format!("{base}.expression_hex")).trim_matches('"'));
        assert_eq!(eval_int(&expr).unwrap(), Value::Int(expected), "{name}");
        assert_eq!(
            int(get(&evidence, &format!("{base}.result"))),
            expected,
            "{name}"
        );
        assert_eq!(get(&evidence, &format!("{base}.errors")), "[]", "{name}");
    }
    for name in [
        "float_to_int_1_9",
        "float_to_int_neg_1_9",
        "float_to_int_2_pow_63",
        "float_to_int_below_min",
        "float_to_int_pos_inf",
        "float_to_int_neg_inf",
        "float_to_int_nan",
    ] {
        let base = format!("vectors.{name}");
        let expr = unhex(get(&evidence, &format!("{base}.expression_hex")).trim_matches('"'));
        let instrs = decode(&expr).expect("float literal packet");
        let f = f64::from_le_bytes(instrs[0].payload.as_slice().try_into().unwrap());
        assert_eq!(
            yu_model::value::trunc_f64_to_i64(f),
            int(get(&evidence, &format!("{base}.result"))),
            "{name}"
        );
        assert_eq!(get(&evidence, &format!("{base}.errors")), "[]", "{name}");
    }
}

#[test]
fn eval_tag_vectors_are_identical_on_the_game_build() {
    let sdk = evidence!("p3_eval_tags_vectors.flat.tsv");
    let game = evidence!("p3_eval_tags_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("p3_eval_tags_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "4");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(
        get(&diff, "twins.int_eval"),
        get(&check, "code.eval_int.generated")
    );
    assert_eq!(
        get(&diff, "twins.float_eval"),
        get(&check, "code.eval_flt.generated")
    );
}
