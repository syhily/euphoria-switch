use yu_vfs::DataSource;
use yu_vfs::EntryKind;
use yu_vfs::LookupKey;

use crate::Failure;
use crate::project::CODEC;

pub fn find_scenario_dirs(
    source: &dyn DataSource,
    dir_bytes: &[u8],
    display: &str,
    depth: usize,
    skip_prefix: Option<&[u8]>,
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), Failure> {
    if depth > 3 {
        return Ok(());
    }
    let key = if dir_bytes.is_empty() {
        LookupKey::root()
    } else {
        LookupKey::new(dir_bytes, CODEC).map_err(|e| Failure::runtime(format!("invalid directory key: {e}")))?
    };
    let entries = match source.list(&key) {
        Ok(entries) => entries,
        Err(diag) if diag.is_missing() => return Ok(()),
        Err(diag) => return Err(Failure::runtime(format!("failed to list {display}: {diag}"))),
    };
    for entry in entries {
        if !matches!(entry.kind, EntryKind::Dir) {
            continue;
        }
        let name = display_name(&entry.name);
        let mut child = dir_bytes.to_vec();
        if !child.is_empty() {
            child.push(b'/');
        }
        child.extend_from_slice(&entry.name);
        let child_display = if display.is_empty() {
            name.clone()
        } else {
            format!("{display}/{name}")
        };
        if let Some(skip) = skip_prefix {
            let inside = child.starts_with(skip) && (child.len() == skip.len() || child.get(skip.len()) == Some(&b'/'));
            if inside {
                continue;
            }
        }

        let mut marker = child.clone();
        marker.extend_from_slice(b"/manifest.json");
        if LookupKey::new(&marker, CODEC)
            .map(|key| source.exists(&key))
            .unwrap_or(false)
        {
            continue;
        }
        if is_scenario_dir(&name) {
            out.push((child_display, child));
        } else {
            find_scenario_dirs(source, &child, &child_display, depth + 1, skip_prefix, out)?;
        }
    }
    Ok(())
}

pub fn walk_files(
    source: &dyn DataSource,
    dir_bytes: &[u8],
    dir_display: &str,
    depth: usize,
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), Failure> {
    if depth > 3 {
        return Ok(());
    }
    let key = LookupKey::new(dir_bytes, CODEC).map_err(|e| Failure::runtime(format!("invalid directory key: {e}")))?;
    let entries = match source.list(&key) {
        Ok(entries) => entries,
        Err(diag) if diag.is_missing() => return Ok(()),
        Err(diag) => return Err(Failure::runtime(format!("failed to list {dir_display}: {diag}"))),
    };
    for entry in entries {
        let mut child = dir_bytes.to_vec();
        child.push(b'/');
        child.extend_from_slice(&entry.name);
        let child_display = format!("{dir_display}/{}", display_name(&entry.name));
        match entry.kind {
            EntryKind::Dir => walk_files(source, &child, &child_display, depth + 1, out)?,
            EntryKind::File => {
                let lower = child_display.to_ascii_lowercase();
                if lower.ends_with(".txt") {
                    out.push((child_display, child));
                }
            }
        }
    }
    Ok(())
}

pub fn display_name(bytes: &[u8]) -> String {
    yu_format::Codec::Cp932.decode_lossy(bytes).0.into_iter().collect()
}

pub fn is_scenario_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "scenario" || lower.ends_with("_scenario")
}
