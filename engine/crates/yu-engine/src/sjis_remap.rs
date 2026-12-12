use std::path::{Path, PathBuf};

pub const FAKE_SJISCODE: u16 = 0x824F;

const PATCH: [u8; 5] = [0xB8, 0x4F, 0x82, 0x00, 0x00];

const MAX_EXE_BYTES: u64 = 64 * 1024 * 1024;

pub fn detect(project_root: &Path) -> Option<(u16, PathBuf)> {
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
            if crate::patch::is_helper_exe(&path) {
                return None;
            }
            let len = entry.metadata().ok()?.len();
            (len > 0 && len <= MAX_EXE_BYTES).then_some(path)
        })
        .collect();
    exes.sort();
    for path in exes {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if has_patch(&bytes) {
            return Some((FAKE_SJISCODE, path));
        }
    }
    None
}

fn has_patch(bytes: &[u8]) -> bool {
    bytes.windows(PATCH.len()).any(|window| window == PATCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_mov_eax_824f() {
        assert!(has_patch(&[0x90, 0xB8, 0x4F, 0x82, 0x00, 0x00, 0xC3]));
        assert!(!has_patch(&[0x90, 0xB8, 0x4F, 0x82, 0x00, 0x01, 0xC3]));
        assert!(!has_patch(b"not a pe"));
    }
}
