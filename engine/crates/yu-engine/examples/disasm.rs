//! YSTB 反汇编探针(诊断用)。
//!
//! 从工程数据源读出 `ysc.ybn` / `ysl.ybn` 与 `ysbin/ystNNNNN.ybn`,按
//! ysc 命令表打印指令流;`ysl` 里的标签名插在对应 pc 前。参数窗口按
//! 表达式字节码逐条展开成可读记号(`@0x04a1` / `"文字"` / `+` …)。
//!
//! 用法:
//! `cargo run -q -p yu-engine --example disasm -- <game-root> <script-id> [from-pc] [to-pc]`
//!
//! 本工具只做只读解码,不跑 VM、不改数据。

use std::collections::BTreeMap;
use std::path::Path;

use yu_engine::project::Project;
use yu_format::{ystb, yscm, yslb, Codec as TextCodec};
use yu_vfs::{Codec, LookupKey};

fn cp932(bytes: &[u8]) -> String {
    TextCodec::Cp932.decode_lossy(bytes).0.into_iter().collect()
}

fn read(source: &dyn yu_vfs::DataSource, path: &str) -> Vec<u8> {
    let key = LookupKey::new(path.as_bytes(), Codec::Cp932).expect("key");
    source
        .open(&key)
        .unwrap_or_else(|e| panic!("open {path}: {e:?}"))
}

fn tokens(payload: &[u8]) -> String {
    let mut out = Vec::new();
    let mut at = 0usize;
    while at + 3 <= payload.len() {
        let op = payload[at];
        let len = u16::from_le_bytes([payload[at + 1], payload[at + 2]]) as usize;
        let body = payload.get(at + 3..at + 3 + len).unwrap_or(&[]);
        let tok = match op {
            0x48 | 0x56 | 0x76 => {
                let prefix = body.first().copied().unwrap_or(0);
                let id = if body.len() >= 3 {
                    u16::from_le_bytes([body[1], body[2]])
                } else {
                    0
                };
                let sigil = match prefix {
                    0x40 => "@",
                    0x24 => "$",
                    _ => "?",
                };
                format!("{sigil}0x{id:04x}{}", if op == 0x48 { "" } else { "&" })
            }
            0x42 => format!("{}", body.first().copied().unwrap_or(0) as i8),
            0x57 if body.len() >= 2 => {
                format!("{}", i16::from_le_bytes([body[0], body[1]]))
            }
            0x49 if body.len() >= 4 => {
                format!("{}", i32::from_le_bytes(body[..4].try_into().unwrap()))
            }
            0x4c if body.len() >= 8 => {
                format!("{}L", i64::from_le_bytes(body[..8].try_into().unwrap()))
            }
            0x46 if body.len() >= 8 => {
                format!("{}f", f64::from_le_bytes(body[..8].try_into().unwrap()))
            }
            0x4d => format!("str{}", cp932(&body.iter().copied().filter(|b| *b != 0).collect::<Vec<_>>())),
            0x2b => "+".into(),
            0x2d => "-".into(),
            0x2a => "*".into(),
            0x2f => "/".into(),
            0x29 => "[]".into(),
            0x2c => ",".into(),
            0x21 => "!=".into(),
            0x3d => "==".into(),
            0x3c => "<".into(),
            0x3e => ">".into(),
            0x3a => "<=".into(),
            0x5a => ">=".into(),
            0x26 => "&&".into(),
            0x7c => "||".into(),
            0x28 => "(".into(),
            0x25 => "%".into(),
            other => format!("op{other:02x}"),
        };
        out.push(tok);
        at += 3 + len;
    }
    out.join(" ")
}

/// 单个字符串字面量窗口(`[0x4d][len:u16][字节…]`)直接显示成带引号文本。
fn expr_text(payload: &[u8]) -> Option<String> {
    if payload.len() < 3 || payload[0] != 0x4d {
        return None;
    }
    let text: Vec<u8> = payload[3..].iter().copied().filter(|b| *b != 0).collect();
    Some(format!("{:?}", cp932(&text).trim_matches('"')))
}

fn hex(payload: &[u8]) -> String {
    payload
        .iter()
        .take(20)
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn main() {
    let mut args = std::env::args().skip(1);
    let root = args.next().expect("usage: disasm <game-root> <script-id> [from] [to]");
    let script_id: u32 = args.next().expect("script id").parse().expect("id");
    let from_pc: Option<u32> = args.next().map(|s| s.parse().expect("from"));
    let to_pc: Option<u32> = args.next().map(|s| s.parse().expect("to"));

    let project = Project::discover(Path::new(&root), None).expect("project");
    let source = project.open_source().expect("source");
    let key = project.resolve_script_key(None).expect("key");
    eprintln!("key={}", key.hex());

    let ysc = yscm::CommandTable::parse(&read(source.as_ref(), "ysbin/ysc.ybn"), b"ysc")
        .expect("ysc");
    let ysl = yslb::YslLabels::parse(&read(source.as_ref(), "ysbin/ysl.ybn"), b"ysl")
        .expect("ysl");

    let path = format!("ysbin/yst{script_id:05}.ybn");
    let bytes = read(source.as_ref(), &path);
    let segs = ystb::Segments::decrypt_with_table(&bytes, &key.bytes, &ysc, path.as_bytes())
        .expect("decrypt");
    let script = ystb::decode(&segs, script_id, &ysc, TextCodec::Cp932, path.as_bytes())
        .expect("decode");

    let mut labels: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for entry in &ysl.entries {
        if u32::from(entry.script_no) == script_id {
            labels
                .entry(entry.field_b)
                .or_default()
                .push(cp932(&entry.name));
        }
    }

    let start = from_pc.unwrap_or(0) as usize;
    let end = to_pc.map_or(script.groups.len(), |v| v as usize);
    for (pc, group) in script.groups.iter().enumerate().take(end).skip(start) {
        if let Some(names) = labels.get(&(pc as u32)) {
            println!();
            for name in names {
                println!(";; ===== {name} =====");
            }
        }
        let mut parts = Vec::new();
        for w in &group.windows {
            let rec = w.bytes;
            let id = u16::from_le_bytes([rec[0], rec[1]]);
            let ty = u16::from_le_bytes([rec[2], rec[3]]);
            let len = u32::from_le_bytes([rec[4], rec[5], rec[6], rec[7]]) as usize;
            let off = u32::from_le_bytes([rec[8], rec[9], rec[10], rec[11]]) as usize;
            let payload = segs.args_data.get(off..off + len).unwrap_or(&[]);
            let text = expr_text(payload)
                .unwrap_or_else(|| format!("[{}] {}", hex(payload), tokens(payload)));
            parts.push(format!("#{id}/t{ty} {text}"));
        }
        println!("{pc:5} {:<16} {}", group.command, parts.join(" | "));
    }
}
