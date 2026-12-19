mod decode;
mod segments;

use std::borrow::Cow;

pub use decode::decode;
pub use segments::Segments;
use yu_diag::Boundary;
use yu_diag::Diag;

use crate::Codec;
use crate::code;
use crate::container::u32_at;
use crate::script::yscm::CommandTable;

pub(crate) struct LabelRefContext<'a> {
    pub group_index: u32,
    pub args_data: &'a [u8],
    pub codec: Codec,
    pub origin: &'a [u8],
    pub labels: &'a mut LabelTable,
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
    let version = u32_at(data, 4);
    crate::container::ensure_build_version(version, origin, "YSTB")?;
    Ok(version)
}

fn collect_label_refs(
    by_name: &std::collections::HashMap<&str, u16>,
    table: &CommandTable,
    name: &str,
    windows: &[Window],
    params: LabelRefContext<'_>,
) -> Result<(), Diag> {
    let LabelRefContext {
        group_index,
        args_data,
        codec,
        origin,
        labels,
    } = params;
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
