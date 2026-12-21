use yu_model::expr::Evaluator;
use yu_model::expr::VarAccess;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::push_i64_decimal;

struct StaticVars(Vec<u8>);

impl VarAccess for StaticVars {
    fn read(&mut self, _var: VarRef, _idx: &[i64]) -> Result<Value, yu_diag::Diag> {
        Ok(Value::Str(self.0.clone()))
    }
}

#[test]
fn decimal_formatter_matches_to_string_across_boundaries() {
    for v in [
        0i64,
        1,
        -1,
        9,
        10,
        99,
        100,
        101,
        -99,
        -100,
        1234567890123456789,
        -1234567890123456789,
        i64::MIN,
        i64::MIN + 1,
        i64::MAX,
        i64::MAX - 1,
    ] {
        let mut buf = Vec::new();
        push_i64_decimal(&mut buf, v);
        assert_eq!(String::from_utf8(buf).unwrap(), v.to_string(), "value={v}");
    }
}

#[test]
fn string_concat_in_place_and_ref_operands_preserve_order() {
    let mut access = StaticVars(b"REF".to_vec());
    let mut eval = Evaluator::new(&mut access);
    let mut instrs = Vec::new();
    let mut push_lit = |text: &[u8]| {
        let mut payload = Vec::with_capacity(text.len() + 2);
        payload.push(b'"');
        payload.extend_from_slice(text);
        payload.push(b'"');
        instrs.push(yu_model::expr::RawInstr {
            offset: instrs.len(),
            op: 0x4d,
            payload,
        });
    };
    push_lit(b"alpha-");
    push_lit(b"beta-");
    push_lit(b"gamma");
    instrs.push(yu_model::expr::RawInstr {
        offset: 10,
        op: 0x2b,
        payload: Vec::new(),
    });
    instrs.push(yu_model::expr::RawInstr {
        offset: 11,
        op: 0x2b,
        payload: Vec::new(),
    });
    let mut stack = Vec::new();
    eval.eval_instrs(&instrs, &mut stack).unwrap();
    assert_eq!(
        stack.pop(),
        Some(yu_model::expr::Slot::Val(Value::Str(b"alpha-beta-gamma".to_vec())))
    );

    let mixed = vec![
        yu_model::expr::RawInstr {
            offset: 0,
            op: 0x4d,
            payload: vec![b'"', b'p', b'r', b'e', b'-', b'"'],
        },
        yu_model::expr::RawInstr {
            offset: 1,
            op: 0x48,
            payload: vec![0x24, 1, 0],
        },
        yu_model::expr::RawInstr {
            offset: 2,
            op: 0x2b,
            payload: Vec::new(),
        },
        yu_model::expr::RawInstr {
            offset: 3,
            op: 0x73,
            payload: Vec::new(),
        },
    ];
    let got = eval.eval_value_instrs(&mixed, &mut Vec::new()).unwrap();
    assert_eq!(got, Value::Str(b"pre-REF".to_vec()));
}
