mod decode;
mod segments;
mod walk_v2;

use std::borrow::Cow;

pub use decode::decode;
pub use segments::Segments;
use walk_v2::walk_v2;
use yu_diag::Boundary;
use yu_diag::Diag;

use crate::Codec;
use crate::code;
use crate::container::truncated;
use crate::container::u32_at;
use crate::key::xor_segment;
use crate::script::yscm::CommandTable;

const V2_MIN: u32 = 200;
const V2_MAX: u32 = 300;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct V2Raw {
    pub code: Vec<u8>,

    pub expr: Vec<u8>,

    pub padding: [u32; 3],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Layout {
    V5,

    V2(V2Raw),
}

impl Layout {
    #[must_use]
    pub fn is_v2(&self) -> bool {
        matches!(self, Layout::V2(_))
    }
}

fn encrypt_v2(segs: &Segments, raw: &V2Raw, key: &[u8; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity(0x20 + raw.code.len() + raw.expr.len() + segs.trailing.len());
    out.extend_from_slice(b"YSTB");
    out.extend_from_slice(&segs.version.to_le_bytes());
    out.extend_from_slice(&(raw.code.len() as u32).to_le_bytes());
    out.extend_from_slice(&(raw.expr.len() as u32).to_le_bytes());
    out.extend_from_slice(&((0x20 + raw.code.len()) as u32).to_le_bytes());
    for word in raw.padding {
        out.extend_from_slice(&word.to_le_bytes());
    }
    for seg in [&raw.code, &raw.expr] {
        let mut copy = seg.clone();
        xor_segment(&mut copy, key);
        out.extend_from_slice(&copy);
    }
    out.extend_from_slice(&segs.trailing);
    out
}

fn ystb_version(data: &[u8], origin: &[u8]) -> Result<u32, Diag> {
    if data.len() < 0x20 || &data[0..4] != b"YSTB" {
        return Err(Diag::fatal(code::MAGIC, Boundary::Format)
            .at_data(origin, 0)
            .with_detail(format!(
                "magic mismatch: expected YSTB, got {:?}",
                String::from_utf8_lossy(data.get(0..4).unwrap_or(b""))
            )));
    }
    Ok(u32_at(data, 4))
}

#[must_use]
pub fn is_v2(version: u32) -> bool {
    V2_MIN < version && version < V2_MAX
}

fn v2_header(data: &[u8], origin: &[u8]) -> Result<(usize, usize, usize, [u32; 3]), Diag> {
    let code_size = u32_at(data, 8) as usize;
    let expr_size = u32_at(data, 0x0c) as usize;
    let expr_offset = u32_at(data, 0x10) as usize;
    let expected = checked_at(0x20, code_size, origin)?;
    if expected != expr_offset {
        return Err(Diag::fatal(code::YBN_LAYOUT, Boundary::Format)
            .at_data(origin, 0x10)
            .with_detail(format!(
                "V2 header does not close: expr_offset {expr_offset:#x} != 0x20 + code_size {expected:#x}"
            )));
    }
    Ok((
        code_size,
        expr_size,
        expr_offset,
        [u32_at(data, 0x14), u32_at(data, 0x18), u32_at(data, 0x1c)],
    ))
}

struct V2Inst {
    head: u32,
    op: u8,
    argc: u8,
    line: u32,

    args_at: usize,

    args_len: usize,
}

fn control_ops(table: &CommandTable) -> Vec<u8> {
    ["IF", "ELSE", "LOOP"]
        .iter()
        .filter_map(|name| table.index_of(name))
        .filter_map(|index| u8::try_from(index).ok())
        .collect()
}

fn returncode_op(table: &CommandTable, origin: &[u8]) -> Result<u8, Diag> {
    table
        .index_of("RETURNCODE")
        .and_then(|index| u8::try_from(index).ok())
        .ok_or_else(|| {
            Diag::fatal(code::YBN_OPCODE, Boundary::Format)
                .at_data(origin, 0)
                .with_detail("V2 decoding requires `RETURNCODE` in the ysc table (by name; no hardcoding)")
        })
}

pub fn v2_code_offsets(data: &[u8], key: &[u8; 4], table: &CommandTable, origin: &[u8]) -> Result<Vec<u32>, Diag> {
    let version = ystb_version(data, origin)?;
    if !is_v2(version) {
        return Err(Diag::fatal(code::YBN_LAYOUT, Boundary::Format)
            .at_data(origin, 4)
            .with_detail(format!(
                "v2_code_offsets got non-V2 version {version} (V5 labels are already instruction indices)"
            )));
    }
    let (code_size, expr_size, expr_offset, _) = v2_header(data, origin)?;
    let code_end = checked_at(0x20, code_size, origin)?;
    let expr_end = checked_at(expr_offset, expr_size, origin)?;
    if expr_end > data.len() {
        return Err(truncated(origin, expr_end, data.len(), "YSTB V2 expr region"));
    }
    let mut code = data[0x20..code_end].to_vec();
    xor_segment(&mut code, key);
    Ok(walk_v2(&code, version, table, expr_size, origin)?
        .iter()
        .map(|i| i.head)
        .collect())
}

#[allow(clippy::too_many_arguments)]
fn collect_label_refs(
    by_name: &std::collections::HashMap<&str, u16>,
    table: &CommandTable,
    name: &str,
    windows: &[Window],
    group_index: u32,
    args_data: &[u8],
    codec: Codec,
    origin: &[u8],
    labels: &mut LabelTable,
) -> Result<(), Diag> {
    let Some(index) = by_name.get(name).copied() else {
        return Ok(());
    };
    let Some(command) = table.commands.get(usize::from(index)) else {
        return Ok(());
    };
    for window in windows {
        let slot = usize::from(u16::from(window.bytes[0]) | u16::from(window.bytes[1]) << 8);
        let Some(arg) = command.args.get(slot) else {
            continue;
        };
        if arg.name.as_ref() != "#" {
            continue;
        }
        let size = window_u32(window, 4) as usize;
        let offset = window_u32(window, 8) as usize;
        let Some(end) = offset.checked_add(size) else {
            continue;
        };
        if size < 5 || end > args_data.len() || args_data[offset] != b'M' {
            continue;
        }
        let len = usize::from(u16::from(args_data[offset + 1]) | u16::from(args_data[offset + 2]) << 8);
        let start = offset + 3;
        let Some(end) = start.checked_add(len) else {
            continue;
        };
        if end > args_data.len() || len < 2 || args_data[start] != b'"' || args_data[end - 1] != b'"' {
            continue;
        }
        let inner = &args_data[start + 1..end - 1];
        let label = codec.decode(inner, origin)?;
        labels.entries.push(LabelRef {
            name: label,
            group: group_index,
        });
    }
    Ok(())
}

fn window_u32(window: &Window, at: usize) -> u32 {
    u32::from(window.bytes[at])
        | u32::from(window.bytes[at + 1]) << 8
        | u32::from(window.bytes[at + 2]) << 16
        | u32::from(window.bytes[at + 3]) << 24
}

fn checked_at(base: usize, len: usize, origin: &[u8]) -> Result<usize, Diag> {
    base.checked_add(len)
        .ok_or_else(|| limit(origin, base as u64, "region boundary"))
}

fn limit(origin: &[u8], at: u64, what: &str) -> Diag {
    Diag::fatal(code::LIMIT, Boundary::Format)
        .at_data(origin, at)
        .with_detail(format!("{what} exceeds the representable range"))
}

fn key_suspect(origin: &[u8], detail: String) -> Diag {
    Diag::fatal(code::YBN_KEY, Boundary::Format)
        .at_data(origin, 0)
        .with_detail(format!(
            "{detail} (structural self-check failed; likely a key mismatch)"
        ))
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecodedScript {
    pub script_id: u32,

    pub groups: Vec<Group>,

    pub labels: LabelTable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub command: Cow<'static, str>,

    pub windows: Vec<Window>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub bytes: [u8; 12],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LabelTable {
    pub entries: Vec<LabelRef>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LabelRef {
    pub name: String,

    pub group: u32,
}
