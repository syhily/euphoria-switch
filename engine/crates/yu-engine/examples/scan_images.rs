use std::collections::HashMap;
use std::path::Path;

use yu_engine::project::Project;
use yu_format::Codec as TextCodec;
use yu_vfs::{Codec, EntryKind, LookupKey};

fn decode(name: &[u8]) -> String {
    TextCodec::Cp932.decode_lossy(name).0.into_iter().collect()
}

fn dims(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.len() >= 24 {
        let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
        return Some((w, h));
    }
    if bytes.starts_with(b"BM") && bytes.len() >= 26 {
        let w = i32::from_le_bytes(bytes[18..22].try_into().ok()?) as u32;
        let h = i32::from_le_bytes(bytes[22..26].try_into().ok()?).unsigned_abs();
        return Some((w, h));
    }
    if bytes.starts_with(b"GIF8") && bytes.len() >= 10 {
        let w = u16::from_le_bytes(bytes[6..8].try_into().ok()?) as u32;
        let h = u16::from_le_bytes(bytes[8..10].try_into().ok()?) as u32;
        return Some((w, h));
    }
    if bytes.starts_with(&[0xff, 0xd8]) {
        let mut i = 2;
        while i + 9 < bytes.len() {
            if bytes[i] != 0xff {
                i += 1;
                continue;
            }
            let marker = bytes[i + 1];
            if (0xc0..=0xcf).contains(&marker) && marker != 0xc4 && marker != 0xc8 && marker != 0xcc
            {
                let h = u16::from_be_bytes(bytes[i + 5..i + 7].try_into().ok()?) as u32;
                let w = u16::from_be_bytes(bytes[i + 7..i + 9].try_into().ok()?) as u32;
                return Some((w, h));
            }
            let len = u16::from_be_bytes(bytes[i + 2..i + 4].try_into().ok()?) as usize;
            i += 2 + len;
        }
    }
    None
}

fn walk(
    source: &dyn yu_vfs::DataSource,
    dir: &str,
    stats: &mut HashMap<String, HashMap<(u32, u32), usize>>,
    samples: &mut HashMap<String, Vec<String>>,
) {
    let Ok(key) = LookupKey::new(dir.as_bytes(), Codec::Cp932) else {
        return;
    };
    let Ok(entries) = source.list(&key) else {
        return;
    };
    for entry in entries {
        let name = decode(&entry.name);
        if name.is_empty() || name == "." || name == ".." {
            continue;
        }
        let path = format!("{dir}/{name}");
        match entry.kind {
            EntryKind::Dir => walk(source, &path, stats, samples),
            EntryKind::File => {
                let lower = name.to_ascii_lowercase();
                if !(lower.ends_with(".png")
                    || lower.ends_with(".bmp")
                    || lower.ends_with(".jpg")
                    || lower.ends_with(".jpeg")
                    || lower.ends_with(".gif"))
                {
                    continue;
                }
                let Ok(key) = LookupKey::new(path.as_bytes(), Codec::Cp932) else {
                    continue;
                };
                let Ok(prefix) = source.open_prefix(&key, 512) else {
                    continue;
                };
                if let Some((w, h)) = dims(&prefix) {
                    if (w, h) == (1280, 768) {
                        println!("1280x768: {path}");
                    }
                    let root = dir.split('/').next().unwrap_or(dir).to_string();
                    *stats
                        .entry(root.clone())
                        .or_default()
                        .entry((w, h))
                        .or_default() += 1;
                    let list = samples.entry(root).or_default();
                    if list.len() < 8 {
                        list.push(format!("{path} ({w}x{h})"));
                    }
                }
            }
        }
    }
}

fn main() {
    let root = std::env::args().nth(1).expect("game dir");
    let project = Project::discover(Path::new(&root), None).expect("project");
    let source = project.open_source().expect("source");
    let mut stats = HashMap::new();
    let mut samples = HashMap::new();
    for dir in ["cg", "bn", "cgsys", "sn"] {
        walk(source.as_ref(), dir, &mut stats, &mut samples);
    }
    for (root, map) in stats {
        let mut v: Vec<_> = map.into_iter().collect();
        v.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        let total: usize = v.iter().map(|(_, n)| *n).sum();
        println!("== {root}: {total} images");
        for ((w, h), n) in v.iter().filter(|((w, _), _)| *w >= 1200) {
            println!("  WIDE {w}x{h}: {n}");
        }
        for ((w, h), n) in v.iter().take(12) {
            println!("  {w}x{h}: {n}");
        }
        if let Some(s) = samples.get(&root) {
            for x in s {
                println!("  e.g. {x}");
            }
        }
    }
}
