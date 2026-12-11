//! `キャラ名定義` 结构探针:倒出 `es.CHAR.NAME` / `es.CHAR.NAME.MARK.SET`
//! 调用点(组下标 = 运行时 pc,即 translate.json `characters[]` 的坐标),
//! 并给出每条注册的 JP 匹配串/显示串。用于两段式名签数据的再生成与
//! 校验(真名对照、识别记号表)。
//!
//! 用法:`cargo run -q -p yu-engine --example charname_probe -- <game-root>`

use std::path::Path;

use yu_engine::project::Project;
use yu_format::{Codec, yscm, ystb, ystl};
use yu_vfs::{Codec as VfsCodec, LookupKey};

fn cp932(bytes: &[u8]) -> String {
    Codec::Cp932.decode_lossy(bytes).0.into_iter().collect()
}

fn read_optional(
    source: &dyn yu_vfs::DataSource,
    path: &str,
) -> Result<Option<Vec<u8>>, String> {
    let key = LookupKey::new(path.as_bytes(), VfsCodec::Cp932)
        .map_err(|e| format!("lookup key {path} is invalid: {e}"))?;
    match source.open(&key) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(diag) if diag.is_missing() => Ok(None),
        Err(diag) => Err(format!("failed to read {path}: {diag}")),
    }
}

/// 窗口载荷里的 `M` 形字符串常量段(与导出器同口径:`off`@[8..12]、
/// `len`@[4..8],载荷以 `'M'` 起始,引号段交给 `yu_format::literal::segments`)。
fn literal_segments<'a>(window: &[u8; 12], args: &'a [u8]) -> Vec<&'a [u8]> {
    let len = u32::from_le_bytes(window[4..8].try_into().unwrap_or([0; 4])) as usize;
    let off = u32::from_le_bytes(window[8..12].try_into().unwrap_or([0; 4])) as usize;
    if len == 0 {
        return Vec::new();
    }
    let Some(payload) = args.get(off..off.saturating_add(len)) else {
        return Vec::new();
    };
    if payload.first() != Some(&b'M') {
        return Vec::new();
    }
    yu_format::literal::segments(payload, Codec::Cp932)
        .into_iter()
        .map(|(_, bytes)| bytes)
        .collect()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let root = args.next().expect("usage: charname_probe <game-root>");
    let project = Project::discover(Path::new(&root), None).expect("project");
    let source = project.open_source().expect("source");

    let key = project.resolve_script_key(None).expect("script key");
    let list_bytes = read_optional(source.as_ref(), "ysbin/yst_list.ybn")
        .expect("reading yst_list")
        .expect("missing yst_list.ybn");
    let list = ystl::ScriptList::parse(&list_bytes, b"ysl").expect("ystl parsing");
    let ysc_bytes = read_optional(source.as_ref(), "ysbin/ysc.ybn")
        .expect("reading ysc")
        .expect("missing ysc.ybn");
    let table = yscm::CommandTable::parse(&ysc_bytes, b"yscm").expect("yscm parsing");

    for entry in &list.entries {
        let path = cp932(&entry.name);
        let lower = path.to_ascii_lowercase();
        if !lower.contains("userdefine") && !lower.contains("char") {
            continue;
        }
        let name = format!("ysbin/yst{:05}.ybn", entry.index);
        let Some(data) = read_optional(source.as_ref(), &name).expect("reading the script") else {
            continue;
        };
        let origin = name.as_bytes();
        let Ok(segs) = ystb::Segments::decrypt(&data, &key.bytes, origin) else {
            continue;
        };
        let Ok(script) = ystb::decode(&segs, entry.index, &table, Codec::Cp932, origin) else {
            continue;
        };
        println!("=== s{:05} {} ===", entry.index, path);
        for (pc, group) in script.groups.iter().enumerate() {
            let mut literals: Vec<String> = Vec::new();
            for window in &group.windows {
                for raw in literal_segments(&window.bytes, &segs.args_data) {
                    literals.push(cp932(raw));
                }
            }
            if literals
                .iter()
                .any(|t| t == "es.CHAR.NAME" || t == "es.CHAR.NAME.MARK.SET")
            {
                println!("pc={pc:>4} {} {:?}", group.command, literals);
            }
        }
    }
}
