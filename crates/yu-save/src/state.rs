mod container;
mod fileact;
mod load;
mod load_block;
mod reserve;
mod slots;
mod write;

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;
use std::path::PathBuf;

use yu_diag::Diag;
use yu_vm::event::Domain;
use yu_vm::event::LoadedBlock;
use yu_vm::event::LoadedVar;
use yu_vm::event::VarSnapshot;
use yu_vm::event::VmEvent;
use yu_vm::tables::YscmTable;
use yu_vm::value::ElemType;
use yu_vm::value::Value;
use yu_vm::value::VarRef;
use yu_vm::value::VarSpace;

use crate::error::code;
use crate::error::{self};
use crate::fs::NativeSaveFs;
use crate::fs::SaveFsHandle;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotFile {
    pub name: String,

    pub size: u64,

    pub blocks: u32,

    pub dnos: BTreeMap<u32, u16>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReservedFact {
    pub dno: u32,

    pub btype: u8,

    pub var_id: u16,

    pub snap: Option<VarSnapshot>,

    pub subs: Vec<(u16, VarSnapshot)>,

    pub image: Option<yu_vm::event::CapturedImage>,
}

pub enum PreservedBlock {
    Modern(Vec<u8>),

    Legacy {
        btype: u8,
        strict: u8,
        var_id: u16,
        raw: Vec<u8>,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SaveSnapshot {
    pub slots: Vec<SlotFile>,

    pub reservations: Vec<ReservedFact>,

    pub save_calls: u64,
    pub load_calls: u64,
    pub saveend_calls: u64,
    pub fileact_calls: u64,
}

pub struct SaveState {
    pub root: PathBuf,

    fs: SaveFsHandle,

    pub writable: bool,

    slots: BTreeMap<String, SlotFile>,

    container_version: Option<u32>,

    learned_version: Option<u32>,

    learned_layout: Option<yu_format::save::yssd::YssdLayout>,

    container_layout: Option<yu_format::save::yssd::YssdLayout>,

    learned_image_layout: Option<crate::image_block::Layout>,

    pub learned_btype0_var_id: Option<crate::profile::Btype0VarId>,

    block_codec: Option<yu_format::save::yssd::BlockCodec>,

    image_layout_override: Option<crate::image_block::Layout>,

    duplicate_dno_error: bool,

    reservations: BTreeMap<u32, ReservedFact>,

    staged_dnos: BTreeSet<u32>,

    staged_blocks: BTreeSet<u32>,

    pub mem_slots: BTreeMap<u32, Vec<u8>>,

    packed_mem: Option<Vec<u8>>,

    mem_pack_pending: bool,

    diags: std::collections::VecDeque<Diag>,
    diags_dropped: u64,
    save_calls: u64,
    load_calls: u64,
    saveend_calls: u64,
    fileact_calls: u64,
}

pub const MAX_DIAGS: usize = 8192;

pub const MAX_MEM_SLOT_BYTES: u32 = 64 * 1024 * 1024;

fn has_absolute_root(path: &Path) -> bool {
    path.is_absolute()
        || ["save:/", "sdmc:/", "romfs:/"]
            .iter()
            .any(|prefix| path.as_os_str().as_encoded_bytes().starts_with(prefix.as_bytes()))
}

pub fn script_visible_root(root: &Path) -> PathBuf {
    use yu_format::Codec;
    let text = root.to_string_lossy().replace('\\', "/");
    let bytes = Codec::Cp932.encode_lossy(&text);
    Codec::Cp932
        .decode(&bytes, b"save-root")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(text))
}

fn snapshot_payload(snap: &VarSnapshot) -> Result<yu_format::save::yssd::YssdValue, Diag> {
    let ty = match snap.ty {
        ElemType::Int => yu_format::save::yssd::YssdValueType::Int,
        ElemType::Float => yu_format::save::yssd::YssdValueType::Flt,
        ElemType::Str => yu_format::save::yssd::YssdValueType::Str,
    };
    let mut data = Vec::new();
    for value in &snap.data {
        match (snap.ty, value) {
            (ElemType::Int, Value::Int(n)) => data.extend_from_slice(&n.to_le_bytes()),
            (ElemType::Int, _) => data.extend_from_slice(&0i64.to_le_bytes()),
            (ElemType::Float, Value::Float(f)) => data.extend_from_slice(&f.to_le_bytes()),
            (ElemType::Float, _) => data.extend_from_slice(&0f64.to_le_bytes()),
            (ElemType::Str, Value::Str(bytes)) => {
                data.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                data.extend_from_slice(bytes);
            }
            (ElemType::Str, _) => data.extend_from_slice(&0u32.to_le_bytes()),
        }
    }
    Ok(yu_format::save::yssd::YssdValue {
        ty,
        dims: snap.dims.clone(),
        data,
    })
}

fn elect_version(samples: &[(String, u32)]) -> Option<u32> {
    if samples.is_empty() {
        return None;
    }
    let is_slot_save = |name: &str| {
        let bytes = name.as_bytes();
        bytes.len() == 12
            && bytes.starts_with(b"save")
            && bytes[4..9].iter().all(u8::is_ascii_digit)
            && bytes.ends_with(b".sd")
    };
    let mut system: Option<u32> = None;
    let mut system_agree = true;
    for (name, version) in samples {
        if is_slot_save(name) {
            continue;
        }
        match system {
            None => system = Some(*version),
            Some(v) if v == *version => {}
            Some(_) => {
                system_agree = false;
                break;
            }
        }
    }
    if system_agree {
        if let Some(version) = system {
            return Some(version);
        }
    }
    let mut counts: BTreeMap<u32, usize> = BTreeMap::new();
    for (_, version) in samples {
        *counts.entry(*version).or_default() += 1;
    }
    counts
        .into_iter()
        .max_by_key(|&(version, count)| (count, std::cmp::Reverse(version)))
        .map(|(version, _)| version)
}

fn container_version_of(head: &[u8]) -> Option<u32> {
    if head.len() < 8 || &head[..4] != b"YSSD" {
        return None;
    }
    Some(u32::from_le_bytes([head[4], head[5], head[6], head[7]]))
}

fn payload_to_snapshot(value: &yu_format::save::yssd::YssdValue, origin: &[u8], dno: u32) -> Result<VarSnapshot, Diag> {
    let ty = match value.ty {
        yu_format::save::yssd::YssdValueType::Int => ElemType::Int,
        yu_format::save::yssd::YssdValueType::Flt => ElemType::Float,
        yu_format::save::yssd::YssdValueType::Str => ElemType::Str,
    };
    let count = value.element_count() as usize;
    let mut data = Vec::with_capacity(count);
    match ty {
        ElemType::Int | ElemType::Float => {
            for chunk in value.data.chunks_exact(8) {
                if ty == ElemType::Int {
                    data.push(Value::Int(i64::from_le_bytes(chunk.try_into().expect("8B"))));
                } else {
                    data.push(Value::Float(f64::from_le_bytes(chunk.try_into().expect("8B"))));
                }
            }
        }
        ElemType::Str => {
            let mut cursor = 0usize;
            for _ in 0..count {
                let Some(head) = value.data.get(cursor..cursor + 4) else {
                    break;
                };
                let len = u32::from_le_bytes(head.try_into().expect("4B")) as usize;
                cursor += 4;
                let Some(bytes) = value.data.get(cursor..cursor + len) else {
                    break;
                };
                data.push(Value::Str(bytes.to_vec()));
                cursor += len;
            }
        }
    }
    if data.len() != count {
        return Err(error::recoverable(
            code::CONTAINER,
            format!(
                "DNO={dno} ({}): element count mismatch, decoded {}",
                String::from_utf8_lossy(origin),
                count
            ),
        ));
    }
    Ok(VarSnapshot {
        ty,
        dims: value.dims.clone(),
        data,
    })
}

fn space_for(ty: yu_format::save::yssd::YssdValueType) -> VarSpace {
    match ty {
        yu_format::save::yssd::YssdValueType::Int | yu_format::save::yssd::YssdValueType::Flt => VarSpace::At,
        yu_format::save::yssd::YssdValueType::Str => VarSpace::Dollar,
    }
}

fn decode_name(bytes: &[u8]) -> String {
    match yu_format::Codec::Cp932.decode(bytes, b"save-name") {
        Ok(text) => text,
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    }
}
