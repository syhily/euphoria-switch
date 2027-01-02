#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::rc::Rc;

use yu_diag::Diag;
use yu_format::script::ystb::Segments;
use yu_model::event::ArgValue;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_vm::BootConfig;
use yu_vm::Vm;
use yu_vm::vm::ExecState;
use yu_vm::vm::GosubFrame;

const GOSUB: u8 = 0;
const RETURN: u8 = 1;
const WAIT: u8 = 9;
const CGACT: u8 = 18;

#[derive(Default)]
struct Host {
    vertical: Vec<bool>,
    events: Vec<(String, bool)>,
    active: bool,
}

struct SharedHost(Rc<RefCell<Host>>);

impl yu_model::event::GraphicsHost for SharedHost {
    fn apply_event(&mut self, ev: &VmEvent) {
        if let VmEvent::DomainCall { name, .. } = ev {
            let mut host = self.0.borrow_mut();
            let active = host.active;
            host.events.push((name.clone(), active));
        }
    }

    fn query(&mut self, _command: &str, _args: &[ArgValue]) -> Result<Value, Diag> {
        Ok(Value::Int(0))
    }

    fn set_vertical_text(&mut self, active: bool) {
        let mut host = self.0.borrow_mut();
        host.active = active;
        host.vertical.push(active);
    }
}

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
    emit(GOSUB, &[(0, 3, literal("es.TX.OUTPUT.ONE.W"))]);
    emit(CGACT, &[(0, 3, literal("after"))]);
    emit(RETURN, &[]);
    emit(CGACT, &[(0, 3, literal("inside"))]);
    emit(RETURN, &[]);

    let mut ysl = Vec::new();
    ysl.extend_from_slice(b"YSLB");
    ysl.extend_from_slice(&474u32.to_le_bytes());
    ysl.extend_from_slice(&2u32.to_le_bytes());
    ysl.resize(ysl.len() + yu_format::script::yslb::HASH_BLOCK_BYTES, 0);
    label_record(&mut ysl, b"SYSTEM_START", 0);
    label_record(&mut ysl, b"es.TX.OUTPUT.ONE.W", 4);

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
fn vertical_output_label_switches_the_host_flag_only_inside_the_routine() {
    let mut vm = build_vm();
    let host = Rc::new(RefCell::new(Host::default()));
    vm.set_graphics_host(Box::new(SharedHost(Rc::clone(&host))));

    let timeline = yu_model::input::InputTimeline::default();
    for _ in 0..8 {
        vm.tick(&timeline);
    }
    assert!(vm.outbox.take_diags().is_empty(), "unexpected diagnostics");

    let host = host.borrow();
    assert_eq!(host.vertical, vec![true, false]);
    assert_eq!(
        host.events,
        vec![("CGACT".to_owned(), true), ("CGACT".to_owned(), false)]
    );
}

#[test]
fn in_vertical_text_follows_the_marked_frames() {
    let mut st = ExecState::new(0, 0);
    assert!(!st.in_vertical_text());
    let mut frame = GosubFrame::new(0, 1, 0);
    frame.vertical_text = true;
    st.frames.push(Box::new(frame));
    assert!(st.in_vertical_text());
    st.frames.push(Box::new(GosubFrame::new(0, 2, 0)));
    assert!(
        st.in_vertical_text(),
        "calls made from the vertical routine stay vertical"
    );
    st.frames.pop();
    st.frames.pop();
    assert!(!st.in_vertical_text());
}
