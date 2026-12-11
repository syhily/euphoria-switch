use std::path::{Path, PathBuf};

const SCALE: f64 = 1.28;

const REFS: usize = 6;

const MAX_EXE_BYTES: u64 = 64 * 1024 * 1024;

pub fn detect(project_root: &Path) -> Option<(f64, PathBuf)> {
    let mut exes: Vec<PathBuf> = std::fs::read_dir(project_root)
        .ok()?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let path = entry.path();
            if !path.is_file() {
                return None;
            }
            let name = path.file_name()?.to_str()?;
            if !name.to_ascii_lowercase().ends_with(".exe") {
                return None;
            }
            let len = entry.metadata().ok()?.len();
            (len <= MAX_EXE_BYTES).then_some(path)
        })
        .collect();
    exes.sort();
    for path in exes {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if let Some(scale) = detect_in_exe(&bytes) {
            return Some((scale, path));
        }
    }
    None
}

fn detect_in_exe(bytes: &[u8]) -> Option<f64> {
    let pe = pe32_image_base(bytes)?;
    let (image_base, sections) = pe;
    let needle = SCALE.to_le_bytes();
   
    let mut at = None;
    let mut pos = 0usize;
    while let Some(i) = find(&bytes[pos..], &needle) {
        let off = pos + i;
        if at.is_some() {
            return None;
        }
        at = Some(off);
        pos = off + 1;
    }
    let off = at?;
   
    let va = file_offset_to_va(image_base, &sections, off)?;
   
    let ref_bytes = va.to_le_bytes();
    let mut refs = 0usize;
    let mut pos = 0usize;
    while let Some(i) = find(&bytes[pos..], &ref_bytes) {
        refs += 1;
        if refs > REFS {
            return None;
        }
        pos += i + 1;
    }
    (refs == REFS).then_some(SCALE)
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

struct Section {
    va: u32,
    raw_ptr: u32,
    raw_size: u32,
}

fn pe32_image_base(bytes: &[u8]) -> Option<(u32, Vec<Section>)> {
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return None;
    }
    let e_lfanew = u32_at(bytes, 0x3c)? as usize;
    if bytes.get(e_lfanew..e_lfanew + 4)? != b"PE\0\0" {
        return None;
    }
    let coff = e_lfanew + 4;
    let machine = u16_at(bytes, coff)?;
    if machine != 0x014c {
       
        return None;
    }
    let nsec = u16_at(bytes, coff + 2)? as usize;
    let size_opt = u16_at(bytes, coff + 16)? as usize;
    let opt = coff + 20;
    let magic = u16_at(bytes, opt)?;
    if magic != 0x10b {
        return None;
    }
    let image_base = u32_at(bytes, opt + 28)?;
    let secs = opt + size_opt;
    let mut sections = Vec::with_capacity(nsec);
    for i in 0..nsec {
        let s = secs.checked_add(i.checked_mul(40)?)?;
        sections.push(Section {
            va: u32_at(bytes, s + 12)?,
            raw_size: u32_at(bytes, s + 16)?,
            raw_ptr: u32_at(bytes, s + 20)?,
        });
    }
    Some((image_base, sections))
}

fn file_offset_to_va(image_base: u32, sections: &[Section], off: usize) -> Option<u32> {
    let off = u32::try_from(off).ok()?;
    sections.iter().find_map(|section| {
        let end = section.raw_ptr.checked_add(section.raw_size)?;
        (section.raw_ptr <= off && off < end).then(|| {
            image_base
                .wrapping_add(section.va)
                .wrapping_add(off - section.raw_ptr)
        })
    })
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::detect_in_exe;

   
    fn synthetic(refs: usize, with_constant: bool) -> Vec<u8> {
        const RAW_PTR: usize = 0x200;
        const RAW_SIZE: usize = 0x200;
        const SEC_VA: u32 = 0x1000;
        const IMAGE_BASE: u32 = 0x400000;
        let mut b = vec![0u8; RAW_PTR + RAW_SIZE];
        b[0..2].copy_from_slice(b"MZ");
        b[0x3c..0x40].copy_from_slice(&0x40u32.to_le_bytes());
        b[0x40..0x44].copy_from_slice(b"PE\0\0");
        b[0x44..0x46].copy_from_slice(&0x014cu16.to_le_bytes());

        b[0x46..0x48].copy_from_slice(&1u16.to_le_bytes());

        b[0x54..0x56].copy_from_slice(&224u16.to_le_bytes());

        let opt = 0x58;
        b[opt..opt + 2].copy_from_slice(&0x10bu16.to_le_bytes());
        b[opt + 28..opt + 32].copy_from_slice(&IMAGE_BASE.to_le_bytes());
        let sec = opt + 224;
        b[sec + 12..sec + 16].copy_from_slice(&SEC_VA.to_le_bytes());
        b[sec + 16..sec + 20].copy_from_slice(&(RAW_SIZE as u32).to_le_bytes());
        b[sec + 20..sec + 24].copy_from_slice(&(RAW_PTR as u32).to_le_bytes());
        let data = RAW_PTR;
        let const_off = data + 0x10;
        if with_constant {
            b[const_off..const_off + 8].copy_from_slice(&1.28f64.to_le_bytes());
        }
        let va = IMAGE_BASE + SEC_VA + 0x10;
        for i in 0..refs {
            let at = data + 0x100 + i * 4;
            b[at..at + 4].copy_from_slice(&va.to_le_bytes());
        }
        b
    }

    #[test]
    fn fingerprint_matches_unique_constant_with_six_refs() {
        assert_eq!(detect_in_exe(&synthetic(6, true)), Some(1.28));
    }

    #[test]
    fn fingerprint_rejects_wrong_ref_count() {
        assert_eq!(detect_in_exe(&synthetic(5, true)), None);
        assert_eq!(detect_in_exe(&synthetic(7, true)), None);
    }

    #[test]
    fn fingerprint_rejects_missing_constant() {
        assert_eq!(detect_in_exe(&synthetic(6, false)), None);
    }
}
