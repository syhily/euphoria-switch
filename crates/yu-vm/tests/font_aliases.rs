#![allow(clippy::unwrap_used)]

use yu_format::Codec;
use yu_format::script::ystb::Segments;
use yu_vm::BootConfig;
use yu_vm::Vm;

fn str_literal(text: &str) -> Vec<u8> {
    let encoded = Codec::Cp932.encode(text, b"test").unwrap();
    let mut out = vec![0x4d];
    out.extend_from_slice(&((encoded.len() + 2) as u16).to_le_bytes());
    out.push(b'"');
    out.extend_from_slice(&encoded);
    out.push(b'"');
    out
}

fn var_at(id: u16) -> Vec<u8> {
    vec![0x48, 3, 0, 0x40, (id & 0xff) as u8, (id >> 8) as u8]
}

fn int8(v: u8) -> Vec<u8> {
    vec![0x42, 1, 0, v]
}

struct Builder {
    segs: Segments,
    argc_sum: usize,
}

impl Builder {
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
            argc_sum: 0,
        }
    }

    fn emit(&mut self, op: u8, windows: &[(u8, u16, Option<Vec<u8>>)]) {
        self.segs.inst.extend_from_slice(&[op, windows.len() as u8, 0, 0]);
        self.argc_sum += windows.len();
        for (kind, ty, payload) in windows {
            self.segs.args_index.push(*kind);
            self.segs.args_index.push(0);
            self.segs.args_index.extend_from_slice(&ty.to_le_bytes());
            match payload {
                Some(bytes) => {
                    self.segs
                        .args_index
                        .extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                    self.segs
                        .args_index
                        .extend_from_slice(&(self.segs.args_data.len() as u32).to_le_bytes());
                    self.segs.args_data.extend_from_slice(bytes);
                }
                None => {
                    self.segs.args_index.extend_from_slice(&0u32.to_le_bytes());
                    self.segs.args_index.extend_from_slice(&0u32.to_le_bytes());
                }
            }
        }
        self.segs.count += 1;
        self.segs.line_numbers.extend_from_slice(&self.segs.count.to_le_bytes());
    }

    fn emit_if(&mut self, cond: Vec<u8>, else_pc: u32, end_pc: u32) {
        let first = self.argc_sum;
        self.emit(3, &[(0, 1, Some(cond)), (0, 0, None), (0, 0, None)]);
        for (offset, target) in [(1, else_pc), (2, end_pc)] {
            let at = (first + offset) * 12;
            self.segs.args_index[at + 4..at + 8].copy_from_slice(&target.to_le_bytes());
        }
    }

    fn finish(self) -> Vec<u8> {
        assert_eq!(self.argc_sum * 12, self.segs.args_index.len());
        self.segs.encrypt(474, &yu_format::key::SCRIPT_KEY)
    }
}

#[test]
fn font_alias_literals_rewrite_values_and_keep_branch_targets() {
    let mut src = yu_test_support::synthetic::engine_vm_source();
    let key = yu_format::key::SCRIPT_KEY;

    let mut b = Builder::new();
    b.emit(
        10,
        &[(0, 3, Some(var_at(1500))), (1, 3, Some(str_literal("ＭＳ ゴシック")))],
    );
    b.emit(
        10,
        &[(0, 3, Some(var_at(1501))), (1, 3, Some(str_literal("MiSans VF")))],
    );

    let mut cond_true = str_literal("ＭＳ ゴシック");
    cond_true.extend_from_slice(&str_literal("ＭＳ ゴシック"));
    cond_true.extend_from_slice(&[0x3d, 0, 0]);

    b.emit_if(cond_true, 4, 5);
    b.emit(10, &[(0, 3, Some(var_at(1502))), (1, 3, Some(int8(111)))]);
    b.emit(6, &[]);
    b.emit(14, &[]);

    src.insert(b"ysbin/yst00000.ybn", b.finish()).unwrap();

    let mut cfg = BootConfig {
        script_key: key,
        ..BootConfig::default()
    };
    cfg.yscf_lenient = true;
    let mut vm = Vm::boot(Box::new(src), cfg).expect("boot vm");
    vm.apply_global_initial_values();
    vm.apply_script_locals(0);
    vm.declare_variable(
        yu_model::value::VarRef::new(yu_model::value::VarSpace::At, 1500),
        yu_model::value::ElemType::Str,
        &[],
        &yu_model::value::Value::Str(Vec::new()),
    );
    vm.declare_variable(
        yu_model::value::VarRef::new(yu_model::value::VarSpace::At, 1501),
        yu_model::value::ElemType::Str,
        &[],
        &yu_model::value::Value::Str(Vec::new()),
    );
    vm.declare_variable(
        yu_model::value::VarRef::new(yu_model::value::VarSpace::At, 1502),
        yu_model::value::ElemType::Int,
        &[],
        &yu_model::value::Value::Int(-1),
    );
    let count = vm
        .apply_default_font_aliases("OPPO Sans 4.0", &["ＭＳ ゴシック", "ＭＳ Ｐゴシック"])
        .unwrap();
    assert!(count >= 3, "expected LET and IF literal replacements, got {count}");

    let timeline = yu_model::input::InputTimeline::default();
    for _ in 0..10 {
        vm.tick(&timeline);
    }
    assert!(vm.take_diags().is_empty(), "unexpected diagnostics");

    let read = |id: u16| {
        vm.store()
            .read(yu_model::value::VarRef::new(yu_model::value::VarSpace::At, id), &[])
            .unwrap()
    };
    assert_eq!(
        read(1500),
        yu_model::value::Value::Str(Codec::Cp932.encode("OPPO Sans 4.0", b"t").unwrap())
    );

    assert_eq!(read(1501), yu_model::value::Value::Str(b"MiSans VF".to_vec()));
    assert_eq!(
        read(1502),
        yu_model::value::Value::Int(111),
        "true branch must run when aliased literal matches itself"
    );
}
