use std::path::Path;

use yu_engine::project::Project;
use yu_format::{yscm, ystb, Codec as TextCodec};
use yu_vfs::{Codec, LookupKey};

fn main() {
    let mut args = std::env::args().skip(1);
    let root = args
        .next()
        .expect("usage: cmdscan <game-root> <command> [start] [end]");
    let want = args.next().expect("command").to_ascii_uppercase();
    let from: u32 = args.next().map(|v| v.parse().expect("start")).unwrap_or(0);
    let to: u32 = args.next().map(|v| v.parse().expect("end")).unwrap_or(160);

    let project = Project::discover(Path::new(&root), None).expect("project");
    let source = project.open_source().expect("source");
    let key = project.resolve_script_key(None).expect("key");
    let ysc =
        yscm::CommandTable::parse(&read(source.as_ref(), "ysbin/ysc.ybn"), b"ysc").expect("ysc");

    for script_id in from..to {
        let path = format!("ysbin/yst{script_id:05}.ybn");
        let Some(bytes) = read_opt(source.as_ref(), &path) else {
            continue;
        };
        let Ok(segs) =
            ystb::Segments::decrypt_with_table(&bytes, &key.bytes, &ysc, path.as_bytes())
        else {
            continue;
        };
        let Ok(script) = ystb::decode(&segs, script_id, &ysc, TextCodec::Cp932, path.as_bytes())
        else {
            continue;
        };
        for (pc, group) in script.groups.iter().enumerate() {
            let label = if group.command.eq_ignore_ascii_case("GOSUB") {
                group
                    .windows
                    .first()
                    .and_then(|w| {
                        if w.bytes.len() < 12 {
                            return None;
                        }
                        let len = u32::from_le_bytes(w.bytes[4..8].try_into().ok()?) as usize;
                        let off = u32::from_le_bytes(w.bytes[8..12].try_into().ok()?) as usize;
                        let start = segs.args_data.get(off..off + len)?;
                        let text: Vec<u8> = start.iter().copied().filter(|b| *b != 0).collect();
                        Some(
                            TextCodec::Cp932
                                .decode_lossy(&text)
                                .0
                                .into_iter()
                                .collect::<String>(),
                        )
                    })
                    .unwrap_or_default()
            } else {
                String::new()
            };
            if group.command.eq_ignore_ascii_case(&want)
                || (!label.is_empty() && label.to_ascii_uppercase().contains(&want))
            {
                println!("s{script_id:05}@{pc:<6} {} {}", group.command, label);
            }
        }
    }
}

fn read(source: &dyn yu_vfs::DataSource, path: &str) -> Vec<u8> {
    read_opt(source, path).unwrap_or_else(|| panic!("failed to open {path}"))
}

fn read_opt(source: &dyn yu_vfs::DataSource, path: &str) -> Option<Vec<u8>> {
    let key = LookupKey::new(path.as_bytes(), Codec::Cp932).expect("key");
    source.open(&key).ok()
}
