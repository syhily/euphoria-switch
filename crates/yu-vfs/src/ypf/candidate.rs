use std::fs::File;
use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;
use std::path::Path;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::code;

use crate::ypf::YPF_MAGIC;

pub(super) fn find_embedded_ypf(file: &mut File, file_len: u64, path: &Path) -> Result<Option<u64>, Diag> {
    const CHUNK: usize = 1 << 20;
    let mut buf = vec![0u8; CHUNK + 8];
    let mut pos = 0u64;
    while pos < file_len {
        let want = ((file_len - pos) as usize).min(CHUNK + 8);
        file.seek(SeekFrom::Start(pos)).map_err(|e| io_error(path, e))?;
        file.read_exact(&mut buf[..want]).map_err(|e| io_error(path, e))?;

        let mut start = 0usize;
        while start + 4 <= want {
            let Some(rel) = buf[start..want].windows(4).position(|w| w == b"YSER") else {
                break;
            };
            let at = start + rel;
            if at + 8 <= want {
                let hs = u32::from_le_bytes([buf[at + 4], buf[at + 5], buf[at + 6], buf[at + 7]]);
                if hs > 0 && hs < 0x0100_0000 {
                    let candidate = pos + at as u64 + u64::from(hs);
                    if candidate.checked_add(4).is_some_and(|end| end <= file_len) {
                        file.seek(SeekFrom::Start(candidate)).map_err(|e| io_error(path, e))?;
                        let mut magic = [0u8; 4];
                        file.read_exact(&mut magic).map_err(|e| io_error(path, e))?;
                        if magic == YPF_MAGIC {
                            return Ok(Some(candidate));
                        }
                    }
                }
            }
            start = at + 1;
        }
        if want < CHUNK + 8 {
            break;
        }
        pos += CHUNK as u64;
    }
    Ok(None)
}

pub(super) fn io_error(path: &Path, error: std::io::Error) -> Diag {
    Diag::fatal(code::vfs::IO, Boundary::Data)
        .at_data(path_bytes(path), 0)
        .with_detail(error.to_string())
}

pub(super) fn path_bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy().as_bytes().to_vec()
}
