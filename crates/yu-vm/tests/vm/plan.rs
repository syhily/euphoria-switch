use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_vm::vm::plan::ExprRef;
use yu_vm::vm::plan::Op;
use yu_vm::vm::plan::Plan;
use yu_vm::vm::plan::ScriptBuilder;
use yu_vm::vm::plan::archive::WindowPlans;
use yu_vm::vm::plan::archive::decode;
use yu_vm::vm::plan::archive::encode;

#[test]
fn predecoded_windows_keep_offsets_and_distinguish_invalid_payloads() {
    let mut windows = WindowPlans::default();
    for bytes in [
        b"\x42\x01\x00\x03\x52\x00\x00".as_slice(),
        b"",
        b"\x4d\x08\x00\"a\"",
        b"\x42\x04",
    ] {
        let index = windows.spans.len();
        windows.push(bytes);
        let decoded = windows.materialize(index, bytes).map(|ops| ops.to_vec());
        assert_eq!(decoded, yu_model::expr::decode(bytes).ok());
    }
    assert!(windows.materialize(0, b"\x42").is_none());
    assert!(windows.materialize(4, b"").is_none());
}

#[test]
fn archive_rejects_truncation_and_wrong_command_count() {
    let ops = [Op {
        opcode: 7,
        plan: Plan::LetScalar {
            var: VarRef::new(VarSpace::At, 1500),
            op: 1,
            value: ExprRef::Const(-3),
        },
    }];
    let bytes = encode(&ops, &ScriptBuilder::new()).unwrap();
    for n in 0..bytes.len() {
        assert!(decode(&bytes[..n], 1).is_none());
    }
    assert!(decode(&bytes, 0).is_none());
    let (ops, builder) = decode(&bytes, 1).unwrap();
    assert_eq!(encode(&ops, &builder).unwrap(), bytes);
}

#[test]
fn archive_rejects_non_wire_variants_without_panicking() {
    assert!(
        encode(
            &[Op {
                opcode: 1,
                plan: Plan::NumberedLayers(0)
            }],
            &ScriptBuilder::new()
        )
        .is_err()
    );
    assert!(
        encode(
            &[Op {
                opcode: 1,
                plan: Plan::RowCopy(0)
            }],
            &ScriptBuilder::new()
        )
        .is_err()
    );
    assert!(
        encode(
            &[Op {
                opcode: 1,
                plan: Plan::IfEnd,
            }],
            &ScriptBuilder::new()
        )
        .is_ok()
    );
    let ops = [Op {
        opcode: 2,
        plan: Plan::LetScalar {
            var: VarRef::new(VarSpace::At, 1),
            op: 1,
            value: ExprRef::Direct(0),
        },
    }];
    assert!(encode(&ops, &ScriptBuilder::new()).is_err());
}
