use super::*;
use serde::Deserialize;
use std::path::Path;
use yu_format::{yscm, ystb, Codec};
use yu_rt::text::TextStep;
use yu_rt::TextState;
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
    let table = yscm::CommandTable::parse(
        &read("ysbin/ysc.ybn").context("missing command table")?,
        b"ysc",
    )
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut slots = BTreeMap::<String, Vec<usize>>::new();
    for sid in scenes {
        let path = format!("ysbin/yst{sid:05}.ybn");
        let Some(data) = read(&path) else { continue };
        let segs = ystb::Segments::decrypt_with_table(
            &data,
            &game_config::SCRIPT_KEY,
            &table,
            path.as_bytes(),
        )
        .map_err(|e| anyhow::anyhow!("{e}"))?;
        let script = ystb::decode(&segs, sid, &table, Codec::Cp932, path.as_bytes())
            .map_err(|e| anyhow::anyhow!("{e}"))?;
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
        "preview size or text length out of range"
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
            pages.last_mut().unwrap().push(json!([
                std::str::from_utf8(&g.bytes)?,
                g.x,
                g.y % capacity
            ]));
            count += 1;
        }
    }
    ensure!(
        count == text.chars().count(),
        "engine could not lay out full text; check characters and dimensions"
    );
    Ok(json!({"pages":pages,"width":width,"height":height,"size":size}))
}

fn split_label(full: &str) -> (&str, &str) {
    if let Some((speaker, body)) = full.split_once('：') {
        if !speaker.is_empty()
            && speaker.chars().count() <= 16
            && !speaker.contains(['“', '”', '，', '。', '！'])
        {
            return (speaker, body);
        }
    }
    ("", full)
}

fn inspect_breaks(pages: &[Value]) -> std::collections::BTreeSet<&'static str> {
    let mut warnings = std::collections::BTreeSet::new();
    if pages.len() > 1 {
        warnings.insert("exceeds one page");
    }
    let mut last = None;
    let mut line_length = 0;
    for (n, page) in pages.iter().enumerate() {
        for glyph in page.as_array().unwrap() {
            let ch = glyph[0].as_str().unwrap();
            let pos = (n, glyph[2].as_i64().unwrap());
            if let Some((prev, row)) = last {
                if pos != row {
                    if "，。！？、；：）】》”’".contains(ch) {
                        warnings.insert("closing punctuation at line start");
                    }
                    if "（【《“‘".contains(prev) {
                        warnings.insert("opening punctuation at line end");
                    }
                    if ch == prev && matches!(ch, "…" | "—") {
                        warnings.insert("line break inside ellipsis or dash");
                    }
                    line_length = 0;
                }
            }
            last = Some((ch, pos));
            line_length += 1;
        }
    }
    if line_length == 1
        && last.is_some_and(|(ch, (page, y))| {
            (page > 0 || y > 0) && "，。！？、；：）】》”’…—".contains(ch)
        })
    {
        warnings.insert("isolated punctuation on last line");
    }
    warnings
}

pub(crate) fn audit(root: &Path, request: &Value) -> Result<Value> {
    let font = request["font"].as_str().context("missing font")?;
    ensure!(
        matches!(font, "MiSans" | "OPPOSans" | "OPPOSerif"),
        "unknown font"
    );
    let bytes = std::fs::read(root.join(format!("switch/assets/fonts/{font}.ttf")))
        .context("game font not found")?;
    let face =
        ttf_parser::Face::parse(&bytes, 0).map_err(|_| anyhow::anyhow!("font parse failed"))?;
    let mut coverage = BTreeMap::new();
    let items = request["items"]
        .as_array()
        .context("missing layout paragraph")?;
    let mut issues = vec![];
    let mut settings = json!({"size":request["size"],"width":request["width"],"height":request["height"],"leading":request["leading"]});
    let mut counts = BTreeMap::new();
    for row in items {
        let k = row["key"].as_str().context("missing layout coordinates")?;
        let full = row["text"].as_str().context("missing layout text")?;
        let (label, text) = split_label(full);
        settings["text"] = json!(text);
        let layout = preview(&settings).with_context(|| format!("{k} layout failed"))?;
        let pages = layout["pages"].as_array().unwrap();
        let mut warnings = inspect_breaks(pages);
        if let Some(prior) = counts.insert(k, pages.len()) {
            if prior != pages.len() {
                warnings.insert("dynamic address changes page count");
            }
        }
        if let Some(before) = row["before"].as_str().filter(|b| *b != full) {
            settings["text"] = json!(split_label(before).1);
            if preview(&settings)?["pages"].as_array().unwrap().len() < pages.len() {
                warnings.insert("edit increases page count");
            }
        }
        let missing: std::collections::BTreeSet<_> = full
            .chars()
            .filter(|c| {
                !c.is_whitespace()
                    && !*coverage
                        .entry(*c)
                        .or_insert_with(|| face.glyph_index(*c).is_some())
            })
            .collect();
        let mut hard = !missing.is_empty();
        for name in label.split('／').filter(|s| !s.is_empty()) {
            settings["text"] = json!(name);
            let glyphs = preview(&settings)?;
            if glyphs["pages"].as_array().unwrap().len() > 1
                || glyphs["pages"][0]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|g| g[2] != 0)
            {
                warnings.insert("name tag exceeds window width");
                hard = true;
            }
        }
        if !warnings.is_empty() || hard {
            let mut messages: Vec<_> = warnings.into_iter().map(str::to_owned).collect();
            if !missing.is_empty() {
                messages.push(format!(
                    "{font} missing glyph: {}",
                    missing.into_iter().collect::<String>()
                ));
            }
            issues.push(
                json!({"key":k,"name":row["name"],"messages":messages,"hard":hard,"pages":pages.len(),"text":full}),
            );
        }
    }
    Ok(json!({"checked":items.len(),"issues":issues}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn audit_keeps_both_address_forms_and_reports_new_pages() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let result = audit(
            &root,
            &json!({"size":20,"leading":24,"width":60,"height":27,"font":"MiSans","items":[
            {"key":"k","text":"凛音"},{"key":"k","text":"白夜同学","before":"白夜"},
            {"key":"other","text":"甲乙——"},{"key":"missing","text":"\u{10ffff}"}]}),
        )?;
        assert_eq!(result["checked"], 4);
        let warnings = result["issues"].to_string();
        for phrase in [
            "edit increases page count",
            "dynamic address changes page count",
            "line break inside ellipsis or dash",
            "missing glyph",
        ] {
            assert!(warnings.contains(phrase), "{warnings}");
        }
        assert_eq!(split_label("？？？／叶：你好"), ("？？？／叶", "你好"));
        Ok(())
    }
}
