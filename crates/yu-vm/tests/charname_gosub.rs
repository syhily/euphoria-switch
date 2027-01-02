#![allow(clippy::unwrap_used)]

use yu_format::script::ystb::Segments;
use yu_format::translation::TranslationTable;
use yu_model::input::InputTimeline;
use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_vm::BootConfig;
use yu_vm::Vm;

const CHARNAME_PC: u32 = 10;
const OTHER_PC: u32 = 8;
const GOSUB: u8 = 0;
const RETURN: u8 = 1;
const LET: u8 = 10;

fn label_record(out: &mut Vec<u8>, name: &[u8], pc: u32) {
    out.push(u8::try_from(name.len()).unwrap());
    out.extend_from_slice(name);
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&pc.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
}

fn ysl() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"YSLB");
    out.extend_from_slice(&474u32.to_le_bytes());
    out.extend_from_slice(&3u32.to_le_bytes());
    out.resize(out.len() + yu_format::script::yslb::HASH_BLOCK_BYTES, 0);
    label_record(&mut out, b"SYSTEM_START", 0);
    label_record(&mut out, b"OTHER.SUB", OTHER_PC);
    label_record(&mut out, b"es.TX.CHARNAME.CHK", CHARNAME_PC);
    out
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

fn var(op: u8, space: u8, id: u16) -> Vec<u8> {
    let [lo, hi] = id.to_le_bytes();
    vec![op, 3, 0, space, lo, hi]
}

fn plus() -> Vec<u8> {
    vec![0x2b, 0, 0]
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

    fn emit(&mut self, op: u8, windows: &[(u8, u16, Vec<u8>)]) {
        self.segs.inst.extend_from_slice(&[op, windows.len() as u8, 0, 0]);
        for (kind, ty, payload) in windows {
            self.segs.args_index.extend_from_slice(&[*kind, 0]);
            self.segs.args_index.extend_from_slice(&ty.to_le_bytes());
            self.segs
                .args_index
                .extend_from_slice(&(payload.len() as u32).to_le_bytes());
            self.segs
                .args_index
                .extend_from_slice(&(self.segs.args_data.len() as u32).to_le_bytes());
            self.segs.args_data.extend_from_slice(payload);
        }
        self.segs.count += 1;
        self.segs.line_numbers.extend_from_slice(&self.segs.count.to_le_bytes());
    }

    fn gosub_lit(&mut self, label: &str) {
        self.emit(GOSUB, &[(0, 3, literal(label))]);
    }

    fn let_int(&mut self, id: u16, rhs: Vec<u8>) {
        self.emit(LET, &[(0, 3, var(0x48, 0x40, id)), (1, 3, rhs)]);
    }

    fn let_str(&mut self, id: u16, text: &str) {
        self.emit(LET, &[(0, 3, var(0x48, 0x24, id)), (1, 3, literal(text))]);
    }

    fn finish(self) -> Vec<u8> {
        yu_test_support::encrypt_segments(&self.segs, 474, &yu_format::key::SCRIPT_KEY)
    }
}

fn script_bytes() -> Vec<u8> {
    let mut s = Script::new();
    s.let_str(2700, "es.TX.CHARNAME.CHK");
    s.gosub_lit("es.TX.CHARNAME.CHK");
    s.let_int(2510, int32(11));
    s.emit(GOSUB, &[(0, 3, var(0x48, 0x24, 2700))]);
    s.let_int(2511, int32(22));
    s.gosub_lit("OTHER.SUB");
    s.let_int(2512, int32(33));
    s.emit(RETURN, &[]);
    assert_eq!(s.segs.count, OTHER_PC);

    s.let_int(2520, int32(99));
    s.emit(RETURN, &[]);
    assert_eq!(s.segs.count, CHARNAME_PC);

    let mut inc = var(0x48, 0x40, 2500);
    inc.extend_from_slice(&int32(1));
    inc.extend_from_slice(&plus());
    s.let_int(2500, inc);
    s.emit(RETURN, &[]);

    s.finish()
}

fn run_vm(translation: Option<TranslationTable>) -> Vec<(u16, Value)> {
    let key = yu_format::key::SCRIPT_KEY;
    let mut src = yu_test_support::synthetic::engine_vm_source();
    src.insert(b"ysbin/ysl.ybn", ysl()).unwrap();
    src.insert(b"ysbin/yst00000.ybn", script_bytes()).unwrap();

    let cfg = BootConfig {
        script_key: key,
        translation,
        ..BootConfig::default()
    };
    let mut vm = Vm::boot(Box::new(src), cfg).expect("boot vm");
    for id in [2500u16, 2510, 2511, 2512, 2520] {
        vm.declare_variable(VarRef::new(VarSpace::At, id), ElemType::Int, &[], &Value::Int(0));
    }
    vm.declare_variable(
        VarRef::new(VarSpace::Dollar, 2700),
        ElemType::Str,
        &[],
        &Value::Str(Vec::new()),
    );

    let timeline = InputTimeline::default();
    for _ in 0..3 {
        vm.tick(&timeline);
    }
    let diags = vm.outbox.take_diags();
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    [2500u16, 2510, 2511, 2512, 2520]
        .into_iter()
        .map(|id| {
            let v = vm.store().read(VarRef::new(VarSpace::At, id), &[]).unwrap();
            (id, v)
        })
        .collect()
}

fn word_table() -> TranslationTable {
    let mut table = TranslationTable::default();
    table.insert_word(0, 50, b"line".to_vec());
    table
}

#[test]
fn translated_gosub_skips_charname_split_but_still_returns_to_next_command() {
    let values = run_vm(Some(word_table()));
    assert_eq!(
        values,
        vec![
            (2500, Value::Int(0)),
            (2510, Value::Int(11)),
            (2511, Value::Int(22)),
            (2512, Value::Int(33)),
            (2520, Value::Int(99)),
        ]
    );
}

#[test]
fn untranslated_gosub_still_runs_charname_split() {
    let values = run_vm(None);
    assert_eq!(
        values,
        vec![
            (2500, Value::Int(2)),
            (2510, Value::Int(11)),
            (2511, Value::Int(22)),
            (2512, Value::Int(33)),
            (2520, Value::Int(99)),
        ]
    );
}

#[test]
fn literal_only_translation_does_not_skip_charname_split() {
    let mut table = TranslationTable::default();
    table.insert_literal(0, 50, 0, 0, b"font".to_vec());
    let values = run_vm(Some(table));
    assert_eq!(values[0], (2500, Value::Int(2)));
}
