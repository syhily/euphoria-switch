mod preview;

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Context;
use anyhow::Result;
pub use preview::audit;
pub use preview::preview;
use serde_json::Value;
use serde_json::json;
use yu_format::Codec;
use yu_format::Codec as VfsCodec;
use yu_format::script::yscm;
use yu_format::script::ystb;
use yu_vfs::DataSource;
use yu_vfs::LookupKey;
use yu_vfs::YpfSource;

fn is_address_expression(raw: &[u8]) -> bool {
    (11..=16).contains(&raw.len()) && u16::from_le_bytes([raw[9], raw[10]]) == 2000
}

fn window_raw<'a>(args: &'a [u8], window: &yu_format::script::ystb::Window) -> Option<&'a [u8]> {
    let size = u32::from_le_bytes(window.bytes[4..8].try_into().ok()?) as usize;
    let off = u32::from_le_bytes(window.bytes[8..12].try_into().ok()?) as usize;
    args.get(off..off + size)
}

fn metadata_separator(root: &Path) -> String {
    std::fs::read(root.join("localization/translate/metadata.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|meta| {
            meta["meta"]["text_pipeline"]["two_part_separator"]
                .as_str()
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

pub fn split_address(value: &str, separator: &str) -> Vec<String> {
    if !separator.is_empty() && value.contains(separator) {
        let parts: Vec<_> = value
            .split(separator)
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect();
        if parts.len() > 1 {
            return parts;
        }
    }
    vec![value.trim().to_owned()]
}

pub fn addresses(root: &Path, translations: &BTreeMap<String, String>) -> Result<Vec<String>> {
    let archive = root.join("game/pac/bn.ypf");
    if !archive.is_file() {
        return Ok(Vec::new());
    }
    let source = YpfSource::open(archive, VfsCodec::Cp932).map_err(|e| anyhow::anyhow!("{e}"))?;
    let read = |path: &str| {
        source
            .open(&LookupKey::new(path.as_bytes(), VfsCodec::Cp932).ok()?)
            .ok()
    };
    let table = yscm::CommandTable::parse(&read("ysbin/ysc.ybn").context("missing command table")?, b"ysc")
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let directory = LookupKey::new(b"ysbin", VfsCodec::Cp932).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut scripts: Vec<u32> = source
        .list(&directory)
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .into_iter()
        .filter_map(|entry| {
            let name = std::str::from_utf8(&entry.name).ok()?;
            let name = name.rsplit(['\\', '/']).next()?;
            name.strip_prefix("yst")?.strip_suffix(".ybn")?.parse::<u32>().ok()
        })
        .collect();
    scripts.sort_unstable();
    let separator = metadata_separator(root);
    let mut seen = std::collections::BTreeSet::new();
    let mut names = Vec::new();
    for sid in scripts {
        let path = format!("ysbin/yst{sid:05}.ybn");
        let Some(data) = read(&path) else { continue };
        let Ok(segs) = ystb::Segments::decrypt_with_table(&data, &yu_format::key::SCRIPT_KEY, &table, path.as_bytes())
        else {
            continue;
        };
        let Ok(script) = ystb::decode(&segs, sid, &table, Codec::Cp932, path.as_bytes()) else {
            continue;
        };
        for (pc, group) in script.groups.iter().enumerate() {
            if group.command != "LET" || group.windows.len() < 2 {
                continue;
            }
            let Some(target) = window_raw(&segs.args_data, &group.windows[0]) else {
                continue;
            };
            if !is_address_expression(target) {
                continue;
            }
            let key = format!("literal:s{sid}:pc{pc}:w1:s0");
            let Some(text) = translations.get(&key).filter(|text| !text.trim().is_empty()) else {
                continue;
            };
            for name in split_address(text, &separator) {
                if seen.insert(name.clone()) {
                    names.push(name);
                }
            }
        }
    }
    Ok(names)
}

pub fn slots(root: &Path, scenes: impl Iterator<Item = u32>) -> Result<Value> {
    let archive = root.join("game/pac/bn.ypf");
    if !archive.is_file() {
        return Ok(Value::Null);
    }
    let source = YpfSource::open(archive, VfsCodec::Cp932).map_err(|e| anyhow::anyhow!("{e}"))?;
    let read = |path: &str| {
        source
            .open(&LookupKey::new(path.as_bytes(), VfsCodec::Cp932).ok()?)
            .ok()
    };
    let table = yscm::CommandTable::parse(&read("ysbin/ysc.ybn").context("missing command table")?, b"ysc")
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut slots = BTreeMap::<String, Vec<usize>>::new();
    for sid in scenes {
        let path = format!("ysbin/yst{sid:05}.ybn");
        let Some(data) = read(&path) else { continue };
        let segs = ystb::Segments::decrypt_with_table(&data, &yu_format::key::SCRIPT_KEY, &table, path.as_bytes())
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let script =
            ystb::decode(&segs, sid, &table, Codec::Cp932, path.as_bytes()).map_err(|e| anyhow::anyhow!("{e}"))?;
        for (pc, g) in script.groups.iter().enumerate() {
            if g.command != "_" {
                continue;
            }
            let Some(w) = g.windows.first() else { continue };
            if w.bytes.len() < 12 {
                continue;
            }
            let size = u32::from_le_bytes([w.bytes[4], w.bytes[5], w.bytes[6], w.bytes[7]]) as usize;
            let off = u32::from_le_bytes([w.bytes[8], w.bytes[9], w.bytes[10], w.bytes[11]]) as usize;
            if (11..=16).contains(&size)
                && segs
                    .args_data
                    .get(off..off + size)
                    .is_some_and(|raw| u16::from_le_bytes([raw[9], raw[10]]) == 2000)
            {
                slots.entry(format!("s{sid}")).or_default().push(pc + 1);
            }
        }
    }
    Ok(json!(slots))
}

pub fn split_label(full: &str) -> (&str, &str) {
    if let Some((speaker, body)) = full.split_once('：')
        && !speaker.is_empty()
        && speaker.chars().count() <= 16
        && !speaker.contains(['“', '”', '，', '。', '！'])
    {
        return (speaker, body);
    }
    ("", full)
}
