mod identity_group;
pub use identity_group::Identity;
mod decode;
use decode::{decode_dib_icon, decode_title};

use std::path::{Path, PathBuf};

use yu_format::Codec as TextCodec;

use crate::project::{json_escape, Project};

pub const KERNEL_NAME: &str = "yuris-kernel";

pub const KERNEL_VERSION: &str = env!("CARGO_PKG_VERSION");

#[must_use]
pub fn supported_engine_version(version: u32) -> bool {
    version == 0 || version >= 255
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconImage {
    pub width: u32,
    pub height: u32,

    pub rgba: Vec<u8>,
}

const MAX_EXE_BYTES: u64 = 64 * 1024 * 1024;

#[must_use]
pub fn load_icon(root: &Path) -> Option<IconImage> {
    let mut exes: Vec<(u64, PathBuf)> = std::fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && has_exe_extension(path))
        .filter_map(|path| {
            let len = path.metadata().ok()?.len();
            Some((len, path))
        })
        .collect();
    exes.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    for (len, path) in exes {
        if len == 0 || len > MAX_EXE_BYTES {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if let Some(icon) = icon_from_pe(&bytes) {
            log::debug!(target: "yu-engine::identity", "window icon: {}", path.display());
            return Some(icon);
        }
    }
    None
}

fn has_exe_extension(path: &Path) -> bool {
    path.extension()
        .map(|ext| ext.to_string_lossy().eq_ignore_ascii_case("exe"))
        .unwrap_or(false)
}

struct Pe<'a> {
    data: &'a [u8],

    sections: Vec<(u32, u32, u32, u32)>,
    resource_rva: u32,
}

impl<'a> Pe<'a> {
    fn parse(data: &'a [u8]) -> Option<Self> {
        if data.len() < 0x40 || &data[..2] != b"MZ" {
            return None;
        }
        let pe = read_u32(data, 0x3c)? as usize;
        if pe + 24 > data.len() || &data[pe..pe + 4] != b"PE\0\0" {
            return None;
        }
        let sections = read_u16(data, pe + 6)? as usize;
        let optional_size = read_u16(data, pe + 20)? as usize;
        let optional = pe + 24;
        if optional + optional_size > data.len() {
            return None;
        }
        let magic = read_u16(data, optional)?;
        let data_dirs = match magic {
            0x10b => optional + 96,
            0x20b => optional + 112,
            _ => return None,
        };
        if data_dirs + 24 > data.len() {
            return None;
        }
        let resource_rva = read_u32(data, data_dirs + 16)?;
        let mut sections_out = Vec::with_capacity(sections);
        let table = optional + optional_size;
        for index in 0..sections {
            let at = table + index * 40;
            if at + 40 > data.len() {
                return None;
            }
            let virtual_size = read_u32(data, at + 8)?;
            let virtual_address = read_u32(data, at + 12)?;
            let raw_size = read_u32(data, at + 16)?;
            let raw_pointer = read_u32(data, at + 20)?;
            sections_out.push((
                virtual_address,
                virtual_size.max(raw_size),
                raw_pointer,
                raw_size,
            ));
        }
        Some(Self {
            data,
            sections: sections_out,
            resource_rva,
        })
    }

    fn rva_to_offset(&self, rva: u32) -> Option<usize> {
        for (address, span, raw_pointer, raw_size) in &self.sections {
            if rva >= *address && rva < address.checked_add(*span)? {
                let delta = rva - address;
                if delta >= *raw_size {
                    return None;
                }
                return Some(*raw_pointer as usize + delta as usize);
            }
        }
        None
    }
}

fn dir_entries(data: &[u8], base: usize, offset: usize) -> Option<Vec<(u32, u32)>> {
    let at = base.checked_add(offset)?;
    if at + 16 > data.len() {
        return None;
    }
    let named = read_u16(data, at + 12)? as usize;
    let ids = read_u16(data, at + 14)? as usize;
    let count = named + ids;
    let mut out = Vec::with_capacity(count);
    for index in 0..count {
        let entry = at + 16 + index * 8;
        if entry + 8 > data.len() {
            return None;
        }
        out.push((read_u32(data, entry)?, read_u32(data, entry + 4)?));
    }
    Some(out)
}

fn sub_dir(offset: u32) -> Option<usize> {
    if offset & 0x8000_0000 != 0 {
        Some((offset & 0x7fff_ffff) as usize)
    } else {
        None
    }
}

fn resource_leaves<'a>(pe: &Pe<'a>, base: usize, want_type: u32) -> Vec<(u32, &'a [u8])> {
    let data = pe.data;
    let mut out = Vec::new();
    let Some(types) = dir_entries(data, base, 0) else {
        return out;
    };
    for (type_id, type_offset) in types {
        if type_id != want_type {
            continue;
        }
        let Some(type_dir) = sub_dir(type_offset) else {
            continue;
        };
        let Some(names) = dir_entries(data, base, type_dir) else {
            continue;
        };
        for (id, name_offset) in names {
            let Some(name_dir) = sub_dir(name_offset) else {
                continue;
            };
            let Some(languages) = dir_entries(data, base, name_dir) else {
                continue;
            };
            for (_, language_offset) in languages {
                if let Some(bytes) = resource_data(pe, base, language_offset as usize) {
                    out.push((id, bytes));
                    break;
                }
            }
        }
    }
    out
}

fn resource_data<'a>(pe: &Pe<'a>, base: usize, offset: usize) -> Option<&'a [u8]> {
    let data = pe.data;
    let at = base.checked_add(offset)?;
    if at + 16 > data.len() {
        return None;
    }
    let rva = read_u32(data, at)?;
    let size = read_u32(data, at + 4)? as usize;
    let start = pe.rva_to_offset(rva)?;
    data.get(start..start.checked_add(size)?)
}

fn parse_icon_group(bytes: &[u8]) -> Vec<(u32, u16, u16)> {
    let Some(count) = read_u16(bytes, 4) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for index in 0..usize::from(count) {
        let at = 6 + index * 14;
        if at + 14 > bytes.len() {
            break;
        }
        let width = if bytes[at] == 0 {
            256
        } else {
            u32::from(bytes[at])
        };
        let Some(bpp) = read_u16(bytes, at + 6) else {
            break;
        };
        let Some(id) = read_u16(bytes, at + 12) else {
            break;
        };
        out.push((width, bpp, id));
    }
    out
}

fn icon_rank(entry: (u32, u16, u16)) -> (u8, u32, std::cmp::Reverse<u16>) {
    let (width, bpp, _) = entry;
    if (16..=64).contains(&width) {
        (0, width.abs_diff(32), std::cmp::Reverse(bpp))
    } else {
        (1, u32::MAX - width, std::cmp::Reverse(bpp))
    }
}

fn icon_from_pe(data: &[u8]) -> Option<IconImage> {
    let pe = Pe::parse(data)?;
    if pe.resource_rva == 0 {
        return None;
    }
    let base = pe.rva_to_offset(pe.resource_rva)?;
    let groups = resource_leaves(&pe, base, 14);
    if groups.is_empty() {
        return None;
    }
    let icons = resource_leaves(&pe, base, 3);
    if icons.is_empty() {
        return None;
    }
    let mut candidates: Vec<(u32, u16, u16)> = groups
        .iter()
        .flat_map(|(_, bytes)| parse_icon_group(bytes))
        .collect();
    candidates.sort_by(|a, b| icon_rank(*a).cmp(&icon_rank(*b)));
    for (_, _, id) in candidates {
        let Some((_, bytes)) = icons.iter().find(|(icon_id, _)| *icon_id == u32::from(id)) else {
            continue;
        };
        if let Some(icon) = decode_dib_icon(bytes) {
            return Some(icon);
        }
    }
    None
}

fn read_u16(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn read_u32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn read_i32(data: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}
