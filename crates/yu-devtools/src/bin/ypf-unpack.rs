use std::path::Path;
use std::path::PathBuf;

use yu_format::Codec as TextCodec;
use yu_format::Codec;
use yu_vfs::DataSource;
use yu_vfs::EntryKind;
use yu_vfs::LookupKey;
use yu_vfs::YpfSource;

fn decode(name: &[u8]) -> String {
    TextCodec::Cp932.decode_lossy(name).0.into_iter().collect()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let pack = args.next().expect("usage: ypf-unpack <pack.ypf> <out-dir> [--list]");
    let out = PathBuf::from(args.next().expect("usage: ypf-unpack <pack.ypf> <out-dir> [--list]"));
    let list_only = args.next().as_deref() == Some("--list");

    let source = YpfSource::open(Path::new(&pack), Codec::Cp932).expect("open pack");
    let header = source.header();
    let stats = source.stats();
    println!(
        "{}: version={} entries={} dialect={} profile={}",
        pack,
        header.version,
        header.entry_count,
        source.dialect().as_str(),
        stats.profile.describe()
    );
    println!(
        "index bytes={} name-hash {}/{} compressed={}",
        stats.index_bytes, stats.name_hash_matches, stats.parsed_entries, stats.compressed_entries
    );

    let root = LookupKey::new(b"", Codec::Cp932).unwrap();
    let mut files = 0usize;
    let mut dirs = Vec::new();
    let mut by_ext: std::collections::BTreeMap<String, usize> = Default::default();
    for entry in source.list(&root).expect("list root") {
        match entry.kind {
            EntryKind::Dir => dirs.push(decode(&entry.name)),
            EntryKind::File => {
                files += 1;
                let ext = decode(&entry.name)
                    .rsplit('.')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                *by_ext.entry(ext).or_default() += 1;
            }
        }
    }
    println!("root dirs: {dirs:?}");
    println!("files at root level: {files}, by ext: {by_ext:?}");

    if list_only {
        return;
    }

    let mut written = 0usize;
    let mut failed = Vec::new();
    for info in source.entries() {
        let name = decode(&info.name);
        let key = match LookupKey::new(&info.name, Codec::Cp932) {
            Ok(k) => k,
            Err(e) => {
                failed.push(format!("{name}: {e}"));
                continue;
            }
        };
        match source.open(&key) {
            Ok(bytes) => {
                let dest = out.join(name.replace('\\', "/"));
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent).expect("mkdir");
                }
                if let Err(e) = std::fs::write(&dest, &bytes) {
                    failed.push(format!("{name}: {e}"));
                } else {
                    written += 1;
                }
            }
            Err(e) => failed.push(format!("{name}: {}", e.detail)),
        }
    }
    println!("written {written} files to {}", out.display());
    if !failed.is_empty() {
        println!("FAILED {}:", failed.len());
        for f in failed.iter().take(20) {
            println!("  {f}");
        }
    }
}
