use super::*;
use serde::Deserialize;
use std::path::Path;
use yu_format::{yscm, ystb, Codec};
use yu_rt::{text::TextStep, TextState};
use yu_vfs::{Codec as VfsCodec, DataSource, LookupKey, YpfSource};

#[path = "../../../yu-host-switch/src/game_config.rs"]
mod game_config;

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
    let table = yscm::CommandTable::parse(&read("ysbin/ysc.ybn").context("缺少命令表")?, b"ysc")
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut slots = BTreeMap::<String, Vec<usize>>::new();
    for sid in scenes {
        let path = format!("ysbin/yst{sid:05}.ybn");
        let Some(data) = read(&path) else { continue };
        let segs = ystb::Segments::decrypt_with_table(&data, &game_config::SCRIPT_KEY, &table, path.as_bytes())
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let script =
            ystb::decode(&segs, sid, &table, Codec::Cp932, path.as_bytes()).map_err(|e| anyhow::anyhow!("{e}"))?;
        for (pc, g) in script.groups.iter().enumerate() {
            if g.command != "_" {
                continue;
            }
            let Some(w) = g.windows.first() else { continue };
            let size = u32::from_le_bytes(w.bytes[4..8].try_into().unwrap()) as usize;
            let off = u32::from_le_bytes(w.bytes[8..12].try_into().unwrap()) as usize;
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

#[derive(Deserialize)]
struct Request {
    text: String,
    size: i32,
    leading: i32,
    width: i64,
    height: i64,
}

pub fn preview(payload: &Value) -> Result<Value> {
    let Request {
        text,
        size,
        leading,
        width,
        height,
    } = Request::deserialize(payload)?;
    ensure!(
        text.chars().count() <= 8192
            && (8..=80).contains(&size)
            && (size..=128).contains(&leading)
            && (3 * i64::from(size)..=4096).contains(&width)
            && (i64::from(leading) + 3..=4096).contains(&height),
        "预览尺寸或文本长度超出范围"
    );
    let mut state = TextState::with_codec(Codec::Utf8);
    state.font.sx = size;
    state.font.sy = leading;
    state.set_window(Some((width, 1_000_000)));
    state.append_text(text.as_bytes());
    state.advance_reveal(0, false, true);
    let capacity = (height - 3) / i64::from(leading) * i64::from(leading);
    let mut pages = vec![Vec::new()];
    let mut count = 0;
    for step in state.steps() {
        if let TextStep::Glyph(g) = step {
            if g.y / capacity >= pages.len() as i64 {
                pages.push(Vec::new());
            }
            pages
                .last_mut()
                .unwrap()
                .push(json!([std::str::from_utf8(&g.bytes)?, g.x, g.y % capacity]));
            count += 1;
        }
    }
    ensure!(count == text.chars().count(), "引擎未能排完全文，请检查字符与尺寸");
    Ok(json!({"pages":pages,"width":width,"height":height,"size":size}))
}
