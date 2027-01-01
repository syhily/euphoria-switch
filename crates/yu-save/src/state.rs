mod container;
mod fileact;
mod load;
mod slots;

use std::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;

use yu_diag::Diag;
use yu_model::event::CapturedImage;
use yu_model::event::VarSnapshot;
use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;

use crate::error;
use crate::error::code;
use crate::fs::SaveFsHandle;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotFile {
    pub name: String,
    pub size: u64,
    pub blocks: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ReservedFact {
    Variable { dno: u32, snap: VarSnapshot },
    Image { dno: u32, image: CapturedImage },
}

impl ReservedFact {
    pub fn dno(&self) -> u32 {
        match self {
            Self::Variable { dno, .. } | Self::Image { dno, .. } => *dno,
        }
    }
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
    reservations: BTreeMap<u32, ReservedFact>,
    diags: std::collections::VecDeque<Diag>,
    diags_dropped: u64,
    save_calls: u64,
    load_calls: u64,
    saveend_calls: u64,
    fileact_calls: u64,
}

pub const MAX_DIAGS: usize = 8192;
pub const MAX_SAVE_DNO: u32 = 1024;

fn has_absolute_root(path: &Path) -> bool {
    path.is_absolute()
        || ["save:/", "sdmc:/", "romfs:/"]
            .iter()
            .any(|prefix| path.as_os_str().as_encoded_bytes().starts_with(prefix.as_bytes()))
}

pub fn script_visible_root(root: &Path) -> PathBuf {
    let text = root.to_string_lossy().replace('\\', "/");
    let bytes = yu_format::codec::encode_lossy(&text);
    yu_format::codec::decode(&bytes, b"save-root").map_or_else(|_| PathBuf::from(text), PathBuf::from)
}

fn snapshot_payload(snap: &VarSnapshot) -> yu_format::save::yssd::YssdValue {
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
    yu_format::save::yssd::YssdValue {
        ty,
        dims: snap.dims.clone(),
        data,
    }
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
            for chunk in value.data.as_chunks::<8>().0 {
                if ty == ElemType::Int {
                    data.push(Value::Int(i64::from_le_bytes(*chunk)));
                } else {
                    data.push(Value::Float(f64::from_le_bytes(*chunk)));
                }
            }
        }
        ElemType::Str => {
            let mut cursor = 0usize;
            for _ in 0..count {
                let Some(head) = value.data.get(cursor..cursor + 4) else {
                    break;
                };
                let len = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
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

fn decode_name(bytes: &[u8]) -> String {
    match yu_format::codec::decode(bytes, b"save-name") {
        Ok(text) => text,
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    }
}

impl SaveState {
    pub fn flush(&mut self, file: &str) -> Result<(), Diag> {
        if !self.writable {
            return Err(error::recoverable(
                code::WRITE_REFUSED,
                format!("SAVE[FILE={file}] rejected: the save root is read-only by construction"),
            ));
        }
        let path = self.confined_path(file)?;
        let preserved = self.existing_blocks(&path)?;
        let bytes = self.build_container(preserved)?;
        self.fs.write(&path, &bytes).map_err(|e| {
            error::recoverable(
                code::FILE_WRITE,
                format!("SAVE[FILE={file}] write failed: {e} (target {})", path.display()),
            )
        })?;

        self.reservations.clear();
        self.refresh_flushed_slot(&path, &bytes);
        Ok(())
    }

    pub fn save_end(&mut self) {
        self.saveend_calls += 1;
        self.reservations.clear();
    }
}

impl SaveState {
    pub fn reserve(&mut self, dno: u32, _var: VarRef, snap: &VarSnapshot) -> Result<(), Diag> {
        self.save_calls += 1;
        self.check_reservable_dno(dno)?;
        self.reservations.insert(
            dno,
            ReservedFact::Variable {
                dno,
                snap: snap.clone(),
            },
        );
        Ok(())
    }

    pub fn reserve_image(&mut self, dno: u32, image: &yu_model::event::CapturedImage) -> Result<(), Diag> {
        self.save_calls += 1;
        self.check_reservable_dno(dno)?;
        let expected = image.len_bytes();
        if image.rgba.len() != expected || expected == 0 {
            return Err(error::recoverable(
                code::IMAGE_SHAPE,
                format!(
                    "invalid SAVE[ID] image shape: {}x{} needs {} bytes, has {}",
                    image.width,
                    image.height,
                    expected,
                    image.rgba.len()
                ),
            ));
        }
        self.reservations.insert(
            dno,
            ReservedFact::Image {
                dno,
                image: image.clone(),
            },
        );
        Ok(())
    }
}
