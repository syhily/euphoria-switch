#![allow(clippy::unwrap_used)]

use yu_format::script::ystb::Segments;
use yu_model::input::InputTimeline;
use yu_model::sysvar_abi::SysVarTable;
use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_vm::BootConfig;
use yu_vm::Vm;

const LOOP: u8 = 7;
const LOOPEND: u8 = 8;
const LET: u8 = 10;
const RETURN: u8 = 1;

const PLUS: [u8; 3] = [0x2b, 0, 0];
const MINUS: [u8; 3] = [0x2d, 0, 0];
const MUL: [u8; 3] = [0x2a, 0, 0];
const COMMA: [u8; 3] = [0x2c, 0, 0];
const CLOSE: [u8; 3] = [0x29, 0, 0];

const SLOPE: u16 = 2501;
const OFFSET_INDEX: u16 = 2502;
const ROW: u16 = 2503;
const NEGATIVE_OFFSET: u16 = 2504;
const CONSTANT: u16 = 2505;
const COUNTER: u16 = 2506;

enum Win {
    Payload(u8, Vec<u8>),
    Target(u8, u32),
}

struct Script {
    segs: Segments,
}

impl Script {
    fn new() -> Self {
        Self {
            segs: Segments {
                version: 474,
                count: 0,
                inst: Vec::new(),
                args_index: Vec::new(),
                args_data: Vec::new(),
                line_numbers: Vec::new(),
                tail_word: 0,
                trailing: Vec::new(),
            },
        }
    }

    fn pc(&self) -> u32 {
        self.segs.count
    }

    fn emit(&mut self, op: u8, windows: &[Win]) {
        self.segs.inst.extend_from_slice(&[op, windows.len() as u8, 0, 0]);
        for win in windows {
            self.segs.args_index.extend_from_slice(&[win.kind(), 0, 0, 0]);
            match win {
                Win::Payload(_, payload) => {
                    self.segs
                        .args_index
                        .extend_from_slice(&(payload.len() as u32).to_le_bytes());
                    self.segs
                        .args_index
                        .extend_from_slice(&(self.segs.args_data.len() as u32).to_le_bytes());
                    self.segs.args_data.extend_from_slice(payload);
                }
                Win::Target(_, pc) => {
                    self.segs.args_index.extend_from_slice(&pc.to_le_bytes());
                    self.segs.args_index.extend_from_slice(&0u32.to_le_bytes());
                }
            }
        }
        self.segs.count += 1;
        self.segs.line_numbers.extend_from_slice(&self.segs.count.to_le_bytes());
    }

    fn fill(&mut self, limit: u8, lhs: &[u8], rhs: &[u8]) {
        let end = self.pc() + 2;
        self.emit(LOOP, &[Win::Payload(0, int8(limit)), Win::Target(1, end)]);
        self.emit(LET, &[Win::Payload(0, lhs.to_vec()), Win::Payload(1, rhs.to_vec())]);
        self.emit(LOOPEND, &[]);
        debug_assert_eq!(self.pc(), end + 1);
    }

    fn finish(mut self) -> Vec<u8> {
        self.emit(RETURN, &[]);
        yu_test_support::encrypt_segments(&self.segs, 474, &yu_format::key::SCRIPT_KEY)
    }
}

impl Win {
    fn kind(&self) -> u8 {
        match self {
            Win::Payload(kind, _) | Win::Target(kind, _) => *kind,
        }
    }
}

fn var(op: u8, space: u8, id: u16) -> Vec<u8> {
    let [lo, hi] = id.to_le_bytes();
    vec![op, 3, 0, space, lo, hi]
}

fn at(op: u8, id: u16) -> Vec<u8> {
    var(op, 0x40, id)
}

fn int8(n: u8) -> Vec<u8> {
    vec![0x42, 1, 0, n]
}

fn cat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

fn ysl() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"YSLB");
    out.extend_from_slice(&474u32.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.resize(out.len() + yu_format::script::yslb::HASH_BLOCK_BYTES, 0);
    out.push(b"SYSTEM_START".len() as u8);
    out.extend_from_slice(b"SYSTEM_START");
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

fn script_bytes() -> Vec<u8> {
    let lc = SysVarTable::builtin_abi().id("_LC").expect("_LC in sysvar ABI");
    let counter = at(0x48, lc);
    let mut s = Script::new();
    s.fill(
        4,
        &cat(&[&at(0x56, SLOPE), &counter, &CLOSE]),
        &cat(&[&counter, &int8(3), &MUL]),
    );
    s.fill(
        4,
        &cat(&[&at(0x56, OFFSET_INDEX), &counter, &int8(1), &PLUS, &CLOSE]),
        &cat(&[&int8(5), &counter, &MINUS]),
    );
    s.fill(
        3,
        &cat(&[&at(0x56, ROW), &int8(1), &COMMA, &counter, &CLOSE]),
        &cat(&[&counter, &int8(7), &PLUS]),
    );
    s.fill(
        2,
        &cat(&[&at(0x56, NEGATIVE_OFFSET), &counter, &int8(1), &MINUS, &CLOSE]),
        &cat(&[&int8(2), &counter, &MUL]),
    );
    s.fill(2, &cat(&[&at(0x56, CONSTANT), &counter, &CLOSE]), &int8(7));
    s.fill(2, &cat(&[&at(0x56, COUNTER), &counter, &CLOSE]), &counter.to_vec());
    s.finish()
}

fn run() -> Vm {
    let mut src = yu_test_support::synthetic::engine_vm_source();
    src.insert(b"ysbin/ysl.ybn", ysl()).unwrap();
    src.insert(b"ysbin/yst00000.ybn", script_bytes()).unwrap();
    let cfg = BootConfig {
        script_key: yu_format::key::SCRIPT_KEY,
        ..BootConfig::default()
    };
    let mut vm = Vm::boot(Box::new(src), cfg).expect("boot vm");
    for (id, dims) in [
        (SLOPE, vec![6]),
        (OFFSET_INDEX, vec![6]),
        (ROW, vec![2, 4]),
        (NEGATIVE_OFFSET, vec![6]),
        (CONSTANT, vec![6]),
        (COUNTER, vec![6]),
    ] {
        vm.declare_variable(VarRef::new(VarSpace::At, id), ElemType::Int, &dims, &Value::Int(9));
    }
    let before = vm.store().generation();
    let timeline = InputTimeline::default();
    for _ in 0..2 {
        vm.tick(&timeline);
    }
    let diags = vm.outbox.take_diags();
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
    assert_eq!(
        vm.store().generation() - before,
        6,
        "each loop must be one bulk write rather than per-iteration lets"
    );
    vm
}

fn get(vm: &Vm, id: u16, index: &[i64]) -> i64 {
    match vm.store().read(VarRef::new(VarSpace::At, id), index).unwrap() {
        Value::Int(v) => v,
        other => panic!("{id}{index:?} = {other:?}"),
    }
}

fn row(vm: &Vm, id: u16, indices: &[i64]) -> Vec<i64> {
    indices.iter().map(|&i| get(vm, id, &[i])).collect()
}

#[test]
fn counter_affine_rhs_fills_through_the_fast_path_like_sequential_lets() {
    let vm = run();
    assert_eq!(row(&vm, SLOPE, &[0, 1, 2, 3, 4, 5]), [9, 3, 6, 9, 12, 9]);
    assert_eq!(row(&vm, OFFSET_INDEX, &[0, 1, 2, 3, 4, 5]), [9, 9, 4, 3, 2, 1]);
    assert_eq!(row(&vm, NEGATIVE_OFFSET, &[0, 1, 2, 3, 4, 5]), [2, 4, 9, 9, 9, 9]);
    assert_eq!(row(&vm, COUNTER, &[0, 1, 2, 3]), [9, 1, 2, 9]);
    assert_eq!(row(&vm, CONSTANT, &[0, 1, 2, 3]), [9, 7, 7, 9]);
    assert_eq!(
        [&[0, 1], &[1, 0], &[1, 1], &[1, 2], &[1, 3]].map(|i| get(&vm, ROW, i)),
        [9, 9, 8, 9, 10]
    );
}
