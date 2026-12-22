#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::path::PathBuf;

use yu_engine::project::Project;
use yu_format::Codec as TextCodec;
use yu_format::Codec;
use yu_vfs::EntryKind;
use yu_vfs::LookupKey;

fn decode(name: &[u8]) -> String {
    TextCodec::Cp932.decode_lossy(name).0.into_iter().collect()
}

fn walk(source: &dyn yu_vfs::DataSource, dir: &str, out_root: &Path, count: &mut usize) {
    let key = match LookupKey::new(dir.as_bytes(), Codec::Cp932) {
        Ok(k) => k,
        Err(_) => return,
    };
    let entries = match source.list(&key) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries {
        let name = decode(&entry.name);
        if name.is_empty() || name == "." || name == ".." {
            continue;
        }
        let path = format!("{dir}/{name}");
        match entry.kind {
            EntryKind::Dir => walk(source, &path, out_root, count),
            EntryKind::File => {
                let lower = name.to_ascii_lowercase();
                if !(lower.ends_with(".png")
                    || lower.ends_with(".bmp")
                    || lower.ends_with(".jpg")
                    || lower.ends_with(".jpeg"))
                {
                    continue;
                }
                let Ok(key) = LookupKey::new(path.as_bytes(), Codec::Cp932) else {
                    continue;
                };
                let Ok(bytes) = source.open(&key) else {
                    continue;
                };
                let dest: PathBuf = out_root.join(&path);
                if let Some(parent) = dest.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if std::fs::write(&dest, bytes).is_ok() {
                    *count += 1;
                }
            }
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let root = args.next().expect("game dir");
    let out = args.next().expect("output dir");
    let project = Project::discover(Path::new(&root), None).expect("project");
    let source = project.open_source().expect("source");
    let mut count = 0;
    walk(source.as_ref(), "cgsys", Path::new(&out), &mut count);
    println!("extracted {count} images to {out}");
}
