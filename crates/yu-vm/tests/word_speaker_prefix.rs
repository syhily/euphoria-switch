#![allow(clippy::unwrap_used)]

use yu_format::script::ystb::Segments;
use yu_format::text::TextCodec;
use yu_format::text::TunnelTable;
use yu_format::translation::TranslationTable;
use yu_format::translation::yusub::Yusub;
use yu_model::input::InputTimeline;
use yu_vm::BootConfig;
use yu_vm::Vm;

const RETURN_OP: u8 = 1;

fn literal(text: &str) -> Vec<u8> {
    let encoded = yu_format::codec::encode(text, b"test").unwrap();
    let mut out = vec![0x4d];
    out.extend_from_slice(&u16::try_from(encoded.len() + 2).unwrap().to_le_bytes());
    out.push(b'"');
    out.extend_from_slice(&encoded);
    out.push(b'"');
    out
}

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
    out.extend_from_slice(&1u32.to_le_bytes());
    out.resize(out.len() + yu_format::script::yslb::HASH_BLOCK_BYTES, 0);
    label_record(&mut out, b"SYSTEM_START", 0);
    out
}

fn ysc_with_word() -> (Vec<u8>, u8) {
    let base = yu_test_support::synthetic::engine_vm_source();
    let key = yu_vfs::LookupKey::new(b"ysbin/ysc.ybn").unwrap();
    let src_bytes = yu_vfs::DataSource::open(&base, &key).unwrap();
    let cmd_count = u32::from_le_bytes(src_bytes[8..12].try_into().unwrap());
    let tail_offset =
        src_bytes.len() - yu_format::script::yscm::MESSAGE_COUNT - yu_format::script::yscm::KEY_TABLE_BYTES;
    let mut out = Vec::new();
    out.extend_from_slice(b"YSCM");
    out.extend_from_slice(&474u32.to_le_bytes());
    out.extend_from_slice(&(cmd_count + 1).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&src_bytes[16..tail_offset]);
    out.extend_from_slice(b"WORD");
    out.push(0);
    out.push(0);
    out.resize(
        out.len() + yu_format::script::yscm::MESSAGE_COUNT + yu_format::script::yscm::KEY_TABLE_BYTES,
        0,
    );
    (out, u8::try_from(cmd_count).unwrap())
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

    fn word(&mut self, op: u8) {
        let payload = literal("x");
        self.segs.inst.extend_from_slice(&[op, 1, 0, 0]);
        self.segs.args_index.extend_from_slice(&[0, 0, 0, 0]);
        self.segs
            .args_index
            .extend_from_slice(&(payload.len() as u32).to_le_bytes());
        self.segs
            .args_index
            .extend_from_slice(&(self.segs.args_data.len() as u32).to_le_bytes());
        self.segs.args_data.extend_from_slice(&payload);
        self.segs.count += 1;
        self.segs.line_numbers.extend_from_slice(&self.segs.count.to_le_bytes());
    }

    fn emit(&mut self, op: u8) {
        self.segs.inst.extend_from_slice(&[op, 0, 0, 0]);
        self.segs.count += 1;
        self.segs.line_numbers.extend_from_slice(&self.segs.count.to_le_bytes());
    }

    fn finish(self) -> Vec<u8> {
        yu_test_support::encrypt_segments(&self.segs, 474, &yu_format::key::SCRIPT_KEY)
    }
}

fn run_words(
    translations: &[(u32, Vec<u8>)],
    prefixes: &[(Vec<u8>, Vec<u8>)],
    tunnel: Option<TunnelTable>,
) -> (Vec<u8>, Vec<u8>) {
    let (ysc, word_op) = ysc_with_word();
    let mut script = Script::new();
    for _ in translations {
        script.word(word_op);
    }
    script.emit(RETURN_OP);

    let mut src = yu_test_support::synthetic::engine_vm_source();
    src.insert(b"ysbin/ysc.ybn", ysc).unwrap();
    src.insert(b"ysbin/ysl.ybn", ysl()).unwrap();
    src.insert(b"ysbin/yst00000.ybn", script.finish()).unwrap();

    let mut table = TranslationTable::default();
    for (pc, bytes) in translations {
        table.insert_word(0, *pc, bytes.clone());
    }
    for (m, d) in prefixes {
        table.insert_speaker_name_prefix(m.clone(), d.clone());
    }
    let cfg = BootConfig {
        script_key: yu_format::key::SCRIPT_KEY,
        translation: Some(table),
        tunnel,
        ..BootConfig::default()
    };
    let mut vm = Vm::boot(Box::new(src), cfg).expect("boot vm");
    let timeline = InputTimeline::default();
    for _ in 0..5 {
        vm.tick(&timeline);
    }
    (vm.script_text.text_bytes().to_vec(), vm.script_text.text_flags())
}

#[test]
fn word_replaces_two_part_prefix_only_at_line_start() {
    let prefixes = vec![(
        yu_format::codec::encode("？？？／叶：", b"test").unwrap(),
        yu_format::codec::encode("？？？：", b"test").unwrap(),
    )];
    let (bytes, flags) = run_words(
        &[
            (0, yu_format::codec::encode("？？？／叶：“……”", b"test").unwrap()),
            (1, yu_format::codec::encode("？？？／叶：“後続”", b"test").unwrap()),
        ],
        &prefixes,
        None,
    );
    let expected = yu_format::codec::encode("？？？：“……”？？？／叶：“後続”", b"test").unwrap();
    assert_eq!(bytes, expected);
    let (chars, invalid) = yu_format::codec::decode_lossy(&expected);
    assert_eq!(invalid, 0);
    assert_eq!(flags.len(), chars.len());
}

#[test]
fn word_preserves_revealed_single_part_name() {
    let prefixes = vec![(
        yu_format::codec::encode("？？？／叶：", b"test").unwrap(),
        yu_format::codec::encode("？？？：", b"test").unwrap(),
    )];
    let (bytes, _) = run_words(
        &[(0, yu_format::codec::encode("叶：“小惠！”", b"test").unwrap())],
        &prefixes,
        None,
    );
    assert_eq!(bytes, yu_format::codec::encode("叶：“小惠！”", b"test").unwrap());
}

#[test]
fn word_handles_tunnel_encoded_chars_and_yusub_roundtrip() {
    let texts = ["？？？／惠辅：", "？？？：", "？？？／惠辅：“吗……”", "？？？：“吗……”"];
    let missing: std::collections::BTreeSet<char> = texts
        .iter()
        .flat_map(|t| t.chars())
        .filter(|c| yu_format::codec::encode_char(*c).is_none())
        .collect();
    let mut pairs = Vec::new();
    for (code, ch) in (0x40u16..).zip(missing) {
        let hi = 0xf0u8 + (code >> 8) as u8;
        let lo = code as u8;
        pairs.push(([hi, lo], ch));
    }
    let tunnel = TunnelTable::from_pairs(pairs).unwrap();
    let encode = |s: &str| -> Vec<u8> { encode_with_tunnel(s, &tunnel) };

    let mut table = TranslationTable::default();
    table.insert_speaker_name_prefix(encode("？？？／惠辅："), encode("？？？："));
    let packed = Yusub {
        table,
        tunnel: Some(tunnel.clone()),
    };
    let decoded = Yusub::from_bytes(&packed.to_bytes().unwrap()).unwrap();
    let prefixes = decoded.table.speaker_name_prefixes().to_vec();

    let (bytes, flags) = run_words(&[(0, encode("？？？／惠辅：“吗……”"))], &prefixes, Some(tunnel.clone()));
    let expected = encode("？？？：“吗……”");
    assert_eq!(bytes, expected.as_slice());
    assert_eq!(flags.len(), 9);
    assert_eq!(
        TextCodec::with_tunnel(&tunnel)
            .decode_lossy(&bytes)
            .0
            .into_iter()
            .collect::<String>(),
        "？？？：“吗……”"
    );
}

fn encode_with_tunnel(s: &str, tunnel: &TunnelTable) -> Vec<u8> {
    let mut out = Vec::new();
    for ch in s.chars() {
        if let Some(unit) = yu_format::codec::encode_char(ch) {
            if unit < 0x100 {
                out.push(unit as u8);
            } else {
                out.extend_from_slice(&unit.to_le_bytes());
            }
        } else {
            out.extend_from_slice(&tunnel.encode_char(ch).expect("in tunnel"));
        }
    }
    out
}
