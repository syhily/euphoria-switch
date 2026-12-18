use yu_test_support::evidence;
use yu_test_support::evidence::{get, int};
use yu_vm::value::Value;
use yu_vm::vm::handlers::helpers::compose_window_arg;

#[test]
fn cg_compound_operator_matrix_matches_0474() {
    let evidence = evidence!("ea_sequence_vectors.flat.tsv");
    let live = int(get(&evidence, "cg_alpha_operator_matrix.live_a"));
    let rhs = int(get(&evidence, "cg_alpha_operator_matrix.rhs"));
    let mut checked = 0;
    for i in 0.. {
        let base = format!("cg_alpha_operator_matrix.operators.{i}");
        if !evidence
            .iter()
            .any(|(p, _)| p == &format!("{base}.operator"))
        {
            break;
        }
        let op = int(get(&evidence, &format!("{base}.operator")));
        let expected = int(get(&evidence, &format!("{base}.pending_a")));
        assert_eq!(int(get(&evidence, &format!("{base}.flag"))), 1);
        match op {
            0..=2 => {
                let (value, offset) = compose_window_arg(op as u16, Value::Int(rhs));
                let applied = if offset {
                    live + value.as_int().unwrap()
                } else {
                    value.as_int().unwrap()
                };
                assert_eq!(applied.clamp(0, 256), expected, "operator {op}");
            }
            3 | 4 => {
                let applied = if op == 3 {
                    live.wrapping_mul(rhs)
                } else if rhs == 0 {
                    live
                } else {
                    live.wrapping_div(rhs)
                };
                assert_eq!(applied.clamp(0, 256), expected, "operator {op}");
            }
            other => panic!("unexpected operator {other}"),
        }
        checked += 1;
    }
    assert_eq!(checked, 5);
}

#[test]
fn plus_and_minus_operators_are_distinct() {
    assert_eq!(
        compose_window_arg(1, Value::Int(8)),
        (Value::Int(8), true),
        "+= is a positive increment"
    );
    assert_eq!(
        compose_window_arg(2, Value::Int(8)),
        (Value::Int(-8), true),
        "-= must negate"
    );
    assert_eq!(
        compose_window_arg(2, Value::Float(2.5)),
        (Value::Float(-2.5), true),
        "-= negates floats the same way"
    );
    assert_eq!(
        compose_window_arg(0, Value::Int(256)),
        (Value::Int(256), false),
        "plain assignment sets no increment flag"
    );
}
