#![allow(clippy::unwrap_used)]

use yu_format::script::ystb::Segments;
use yu_vm::BootConfig;
use yu_vm::Vm;
use yu_vm::screen_state::ScreenKind;
use yu_vm::screen_state::ScreenState;
use yu_vm::screen_state::ScreenTransition;

const GOSUB: u8 = 0;
const RETURN: u8 = 1;
const WAIT: u8 = 9;

fn label_record(out: &mut Vec<u8>, name: &[u8], pc: u32) {
    out.push(u8::try_from(name.len()).unwrap());
    out.extend_from_slice(name);
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&pc.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
}

fn literal(text: &str) -> Vec<u8> {
    let encoded = yu_format::codec::encode(text, b"test").unwrap();
    let mut out = vec![0x4d];
    out.extend_from_slice(&u16::try_from(encoded.len() + 2).unwrap().to_le_bytes());
    out.push(b'"');
    out.extend_from_slice(&encoded);
    out.push(b'"');
    out
}

fn int32(n: i32) -> Vec<u8> {
    let mut out = vec![0x49, 4, 0];
    out.extend_from_slice(&n.to_le_bytes());
    out
}

fn build_vm() -> Vm {
    let mut segs = Segments {
        version: 474,
        count: 0,
        inst: Vec::new(),
        args_index: Vec::new(),
        args_data: Vec::new(),
        line_numbers: Vec::new(),
        tail_word: 0,
        trailing: Vec::new(),
    };
    let mut emit = |op: u8, windows: &[(u8, u16, Vec<u8>)]| {
        segs.count += 1;
        segs.line_numbers.extend_from_slice(&segs.count.to_le_bytes());
        segs.inst.extend_from_slice(&[op, windows.len() as u8, 0, 0]);
        for (kind, ty, payload) in windows {
            segs.args_index.extend_from_slice(&[*kind, 0]);
            segs.args_index.extend_from_slice(&ty.to_le_bytes());
            segs.args_index.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            segs.args_index
                .extend_from_slice(&u32::try_from(segs.args_data.len()).unwrap().to_le_bytes());
            segs.args_data.extend_from_slice(payload);
        }
    };
    emit(WAIT, &[(0, 1, int32(1))]);
    emit(GOSUB, &[(0, 3, literal("LOOP.A"))]);
    // RETURN
    emit(RETURN, &[]);

    let mut ysl = Vec::new();
    ysl.extend_from_slice(b"YSLB");
    ysl.extend_from_slice(&474u32.to_le_bytes());
    ysl.extend_from_slice(&2u32.to_le_bytes());
    ysl.resize(ysl.len() + yu_format::script::yslb::HASH_BLOCK_BYTES, 0);
    label_record(&mut ysl, b"SYSTEM_START", 0);
    label_record(&mut ysl, b"LOOP.A", 1);

    let mut src = yu_test_support::synthetic::engine_vm_source();
    src.insert(b"ysbin/ysl.ybn", ysl).unwrap();
    src.insert(
        b"ysbin/yst00000.ybn",
        yu_test_support::encrypt_segments(&segs, 474, &yu_format::key::SCRIPT_KEY),
    )
    .unwrap();
    let cfg = BootConfig {
        script_key: yu_format::key::SCRIPT_KEY,
        ..BootConfig::default()
    };
    Vm::boot(Box::new(src), cfg).unwrap()
}

#[test]
fn screen_state_applies_active_and_return_transitions_and_expires() {
    let mut st = ScreenState::default();
    assert_eq!(st.current(), None);
    st.apply(ScreenTransition::Active(ScreenKind::Title), 1);
    assert_eq!(st.base(), ScreenKind::Title);
    assert_eq!(st.current(), None);
    st.apply(ScreenTransition::Active(ScreenKind::Menu), 2);
    assert_eq!(st.current(), Some(ScreenKind::Menu));
    assert_eq!(st.base(), ScreenKind::Title);
    st.apply(ScreenTransition::Active(ScreenKind::Config), 3);
    assert_eq!(st.overlay(), Some(ScreenKind::Config));
    st.apply(ScreenTransition::Return, 4);
    assert_eq!(st.overlay(), None);
    st.apply(ScreenTransition::Active(ScreenKind::Config), 10);
    st.expire_stale(150);
    assert_eq!(st.overlay(), Some(ScreenKind::Config));
    st.expire_stale(200);
    assert_eq!(st.overlay(), None);
    st.apply(ScreenTransition::Active(ScreenKind::GameMain), 300);
    assert_eq!(st.base(), ScreenKind::GameMain);
    assert_eq!(st.current(), None);
}

#[test]
fn call_task_at_label_stops_before_vm_frame_cap_without_nesting_error() {
    let mut vm = build_vm();
    assert!(
        vm.exec_frames
            .task_positions()
            .iter()
            .any(|(name, _, _)| name == "SYSTEM")
    );

    // Fill SYSTEM GOSUB frames by jumping to recursive GOSUB label (pc 1).
    let mut calls_before_refusal = 0;
    let mut refused = false;
    for _ in 0..100 {
        if vm.call_task_at_label("SYSTEM", b"LOOP.A").unwrap() {
            calls_before_refusal += 1;
        } else {
            refused = true;
            break;
        }
    }
    assert!(refused, "host label calls must stop at frame cap with Ok(false)");
    assert!(
        matches!(calls_before_refusal, 40..=62),
        "expected safety margin below 64 cap, got {calls_before_refusal}"
    );
    assert!(vm.screen_state().current().is_none());
    assert!(
        vm.outbox
            .take_diags()
            .iter()
            .all(|d| !format!("{d:?}").contains("rt.nesting"))
    );
}
