//! 标签检索探针(诊断用)。
//!
//! 从 `ysl.ybn` 倒出全部标签(可按子串过滤),用于给性能场景/宿主找
//! 页面入口与 `MOVIE`/`OP`/字体选择这类演出入口。
//!
//! 用法:`cargo run -q -p yu-engine --example labels -- <game-root> [过滤子串]`

use std::path::Path;

use yu_engine::project::Project;
use yu_format::{Codec as TextCodec, yslb};

fn cp932(bytes: &[u8]) -> String {
    TextCodec::Cp932.decode_lossy(bytes).0.into_iter().collect()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let root = args.next().expect("usage: labels <game-root> [filter substring]");
    let filter = args.next().unwrap_or_default().to_ascii_uppercase();

    let project = Project::discover(Path::new(&root), None).expect("project");
    let source = project.open_source().expect("source");
    let ysl = yslb::YslLabels::parse(
        &read(source.as_ref(), "ysbin/ysl.ybn"),
        b"ysl",
    )
    .expect("ysl");
    let mut rows: Vec<(u32, u32, String)> = ysl
        .entries
        .iter()
        .map(|entry| {
            (
                u32::from(entry.script_no),
                entry.field_b,
                cp932(&entry.name),
            )
        })
        .collect();
    rows.sort();
    for (script, pc, name) in rows {
        if filter.is_empty() || name.to_ascii_uppercase().contains(&filter) {
            println!("s{script:05}@{pc:<6} {name}");
        }
    }
}

fn read(
    source: &dyn yu_vfs::DataSource,
    path: &str,
) -> Vec<u8> {
    let key = yu_vfs::LookupKey::new(path.as_bytes(), yu_vfs::Codec::Cp932).expect("key");
    source
        .open(&key)
        .unwrap_or_else(|e| panic!("open {path}: {e:?}"))
}
