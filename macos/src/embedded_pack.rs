use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::OnceLock;

const FAT_MAGIC: u32 = 0xcafebabe;
const FAT_MAGIC_64: u32 = 0xcafebabf;
const CPU_TYPE_ARM64: u32 = 0x0100_000c;
const LC_SEGMENT_64: u32 = 0x19;
const SECTION_NAME: &[u8] = b"__yulocal";

struct SharedPack {
    file: File,
    offset: u64,
    size: u64,
}

fn shared_pack() -> Result<&'static SharedPack, String> {
    static SHARED: OnceLock<Result<SharedPack, String>> = OnceLock::new();
    SHARED
        .get_or_init(|| {
            let exe = std::env::current_exe().map_err(|error| format!("current_exe failed: {error}"))?;
            open_shared_pack(&exe)
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn read_exact_at(file: &File, mut buf: &mut [u8], mut offset: u64) -> io::Result<()> {
    while !buf.is_empty() {
        match file.read_at(buf, offset) {
            Ok(0) => {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "unexpected end of file"));
            }
            Ok(n) => {
                offset += n as u64;
                buf = &mut buf[n..];
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn be_u64(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

fn le_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn le_u64(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

fn locate_pack_in_macho(file: &File, slice_offset: u64) -> Result<Option<(u64, u64)>, String> {
    let mut header = [0u8; 32];
    read_exact_at(file, &mut header, slice_offset).map_err(|error| error.to_string())?;
    if &header[0..4] != b"\xcf\xfa\xed\xfe" {
        return Ok(None);
    }
    let ncmds = le_u32(&header, 16).ok_or("truncated mach header")? as usize;
    let sizeofcmds = le_u32(&header, 20).ok_or("truncated mach header")? as usize;
    let mut commands = vec![0u8; sizeofcmds];
    read_exact_at(file, &mut commands, slice_offset + 32).map_err(|error| error.to_string())?;

    let mut pos = 0usize;
    for _ in 0..ncmds {
        let cmd = le_u32(&commands, pos).ok_or("load command overrun")?;
        let cmdsize = le_u32(&commands, pos + 4).ok_or("load command overrun")? as usize;
        if cmdsize < 8 || pos.checked_add(cmdsize).is_none_or(|end| end > commands.len()) {
            return Err("invalid load command size".to_string());
        }
        if cmd == LC_SEGMENT_64 {
            if cmdsize < 72 {
                return Err("truncated LC_SEGMENT_64".to_string());
            }
            let nsects = le_u32(&commands, pos + 64).ok_or("truncated segment")? as usize;
            let mut sect = pos + 72;
            for _ in 0..nsects {
                let end = sect.checked_add(80).ok_or("section offset overflow")?;
                if end > pos + cmdsize || end > commands.len() {
                    return Err("section header overrun".to_string());
                }
                let name = &commands[sect..sect + 16];
                if name.split(|b| *b == 0).next() == Some(SECTION_NAME) {
                    let size = le_u64(&commands, sect + 40).ok_or("truncated section")?;
                    let rel_offset = u64::from(le_u32(&commands, sect + 48).ok_or("truncated section")?);
                    if size > 0 {
                        let abs_offset = slice_offset
                            .checked_add(rel_offset)
                            .ok_or("pack file offset overflow")?;
                        return Ok(Some((abs_offset, size)));
                    }
                }
                sect = end;
            }
        }
        pos += cmdsize;
    }
    Ok(None)
}

fn locate_pack_section(file: &File) -> Result<(u64, u64), String> {
    let mut magic_buf = [0u8; 8];
    read_exact_at(file, &mut magic_buf, 0).map_err(|error| error.to_string())?;

    if magic_buf[0..4] == [0xcf, 0xfa, 0xed, 0xfe] {
        return locate_pack_in_macho(file, 0)?
            .ok_or_else(|| "embedded localization section not found in Mach-O image".to_string());
    }

    let magic = be_u32(&magic_buf, 0).ok_or("truncated magic")?;
    match magic {
        FAT_MAGIC | FAT_MAGIC_64 => {
            let nfat = be_u32(&magic_buf, 4).ok_or("truncated fat header")? as usize;
            let entry_size: u64 = if magic == FAT_MAGIC { 20 } else { 32 };
            let table_len = (nfat as u64).checked_mul(entry_size).ok_or("fat table size overflow")?;
            let table_len = usize::try_from(table_len).map_err(|error| error.to_string())?;
            let mut table = vec![0u8; table_len];
            read_exact_at(file, &mut table, 8).map_err(|error| error.to_string())?;

            for i in 0..nfat {
                let base = i * usize::try_from(entry_size).map_err(|error| error.to_string())?;
                let cputype = be_u32(&table, base).ok_or("truncated fat arch")?;
                if cputype != CPU_TYPE_ARM64 {
                    continue;
                }
                let (offset, size) = if magic == FAT_MAGIC {
                    (
                        u64::from(be_u32(&table, base + 8).ok_or("truncated fat arch")?),
                        u64::from(be_u32(&table, base + 12).ok_or("truncated fat arch")?),
                    )
                } else {
                    (
                        be_u64(&table, base + 8).ok_or("truncated fat arch")?,
                        be_u64(&table, base + 16).ok_or("truncated fat arch")?,
                    )
                };
                let slice_end = offset.checked_add(size).ok_or("fat slice range overflow")?;
                if let Some((pack_offset, pack_size)) = locate_pack_in_macho(file, offset)? {
                    let pack_end = pack_offset.checked_add(pack_size).ok_or("pack range overflow")?;
                    if pack_offset < offset || pack_end > slice_end {
                        return Err("pack section outside arm64 slice".to_string());
                    }
                    return Ok((pack_offset, pack_size));
                }
            }
            Err("arm64 slice with embedded localization pack not found in universal binary".to_string())
        }
        _ => Err("executable is neither a Mach-O nor a universal binary".to_string()),
    }
}

fn open_shared_pack(path: &Path) -> Result<SharedPack, String> {
    let file = File::open(path).map_err(|error| format!("open {} failed: {error}", path.display()))?;
    let (offset, size) = locate_pack_section(&file)?;
    Ok(SharedPack { file, offset, size })
}

fn read_range(pack: &SharedPack, offset: usize, len: usize) -> Result<Vec<u8>, String> {
    let offset_u64 = u64::try_from(offset).map_err(|error| error.to_string())?;
    let len_u64 = u64::try_from(len).map_err(|error| error.to_string())?;
    let end = offset_u64.checked_add(len_u64).ok_or("pack range overflow")?;
    if end > pack.size {
        return Err(format!(
            "pack range {offset}..{end} exceeds embedded pack size {}",
            pack.size
        ));
    }
    let mut buf = vec![0u8; len];
    let at = pack.offset.checked_add(offset_u64).ok_or("pack read offset overflow")?;
    read_exact_at(&pack.file, &mut buf, at).map_err(|error| format!("read embedded pack failed: {error}"))?;
    Ok(buf)
}

pub fn read_pack_range_from_file(path: &Path, offset: usize, len: usize) -> Result<Vec<u8>, String> {
    let pack = open_shared_pack(path)?;
    read_range(&pack, offset, len)
}

pub fn read_shared_pack_range(offset: usize, len: usize) -> Result<Vec<u8>, String> {
    read_range(shared_pack()?, offset, len)
}

pub fn pack_section_range_from_file(path: &Path) -> Result<(u64, u64), String> {
    let file = File::open(path).map_err(|error| format!("open {} failed: {error}", path.display()))?;
    locate_pack_section(&file)
}
