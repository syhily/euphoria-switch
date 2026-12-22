use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Context;
use anyhow::Result;
use anyhow::ensure;
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;
use yu_format::Codec;
use yu_model::text::RevealInput;
use yu_model::text::TextState;
use yu_model::text::TextStep;
use yu_model::text::flag;

use crate::review::layout::split_label;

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
    let mut state = TextState::with_codec(Codec);
    state.font.sx = size;
    state.font.sy = leading;
    state.set_window(Some((width, 1_000_000)));

    let mut sentinels = BTreeMap::new();
    let mut next_sentinel = 0usize;
    let mut for_each_char = |ch: char, state: &mut TextState| -> Result<()> {
        if let Some(unit) = Codec.encode_char(ch) {
            let mut buf = Vec::with_capacity(2);
            if unit < 0x100 {
                buf.push(unit as u8);
            } else {
                buf.push((unit & 0xff) as u8);
                buf.push((unit >> 8) as u8);
            }
            state.append_text(&buf);
            return Ok(());
        }
        let pair = loop {
            let lead_idx = next_sentinel / 188;
            let trail_idx = next_sentinel % 188;
            next_sentinel += 1;
            ensure!(lead_idx < 61, "too many non-CP932 characters for preview");
            let lead = if lead_idx < 31 {
                0x81 + lead_idx as u8
            } else {
                0xe0 + (lead_idx - 31) as u8
            };
            let trail = 0x40 + trail_idx as u8;
            if trail == 0x7f {
                continue;
            }
            let pair = [lead, trail];
            if Codec.decode(&pair, b"preview").is_err() {
                break pair;
            }
        };
        sentinels.insert(pair, ch);
        state.append_text(&pair);
        Ok(())
    };

    let mut lines = text.split('\n').peekable();
    while let Some(line) = lines.next() {
        for ch in line.chars().filter(|ch| *ch != '\r') {
            for_each_char(ch, &mut state)?;
        }
        if lines.peek().is_some() {
            state.push_flag_sized(flag::RETURN);
        }
    }
    state.advance_reveal(
        0,
        RevealInput {
            click: false,
            skip: true,
        },
    );

    let capacity = (height - 3) / i64::from(leading) * i64::from(leading);
    let mut pages = vec![Vec::new()];
    let mut count = 0usize;
    for step in state.steps() {
        if let TextStep::Glyph(g) = step {
            if g.y / capacity >= pages.len() as i64 {
                pages.push(Vec::new());
            }
            let glyph = if g.bytes.len() == 2
                && let Some(ch) = sentinels.get(&[g.bytes[0], g.bytes[1]])
            {
                ch.to_string()
            } else {
                Codec
                    .decode(&g.bytes, b"preview")
                    .map_err(|e| anyhow::anyhow!(e.to_string()))?
            };
            if let Some(last_page) = pages.last_mut() {
                last_page.push(json!([glyph, g.x, g.y % capacity]));
            }
            count += 1;
        }
    }
    ensure!(
        count == text.chars().filter(|ch| *ch != '\n' && *ch != '\r').count(),
        "engine could not lay out full text; check characters and dimensions"
    );
    Ok(json!({"pages":pages,"width":width,"height":height,"size":size}))
}

fn inspect_breaks(pages: &[Value]) -> std::collections::BTreeSet<&'static str> {
    let mut warnings = std::collections::BTreeSet::new();
    if pages.len() > 1 {
        warnings.insert("exceeds one page");
    }
    let mut last = None;
    let mut line_length = 0;
    for (n, page) in pages.iter().enumerate() {
        let Some(glyphs) = page.as_array() else { continue };
        for glyph in glyphs {
            let Some(ch) = glyph[0].as_str() else { continue };
            let Some(g_y) = glyph[2].as_i64() else { continue };
            let pos = (n, g_y);
            if let Some((prev, row)) = last
                && pos != row
            {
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
            last = Some((ch, pos));
            line_length += 1;
        }
    }
    if line_length == 1
        && last.is_some_and(|(ch, (page, y))| (page > 0 || y > 0) && "，。！？、；：）】》”’…—".contains(ch))
    {
        warnings.insert("isolated punctuation on last line");
    }
    warnings
}

pub fn audit(root: &Path, request: &Value) -> Result<Value> {
    let font = request["font"].as_str().context("missing font")?;
    ensure!(matches!(font, "MiSans" | "OPPOSans" | "OPPOSerif"), "unknown font");
    let bytes = std::fs::read(root.join(format!("localization/fonts/{font}.ttf"))).context("game font not found")?;
    let face = ttf_parser::Face::parse(&bytes, 0).map_err(|_| anyhow::anyhow!("font parse failed"))?;
    let mut coverage = BTreeMap::new();
    let items = request["items"].as_array().context("missing layout paragraph")?;
    let mut issues = vec![];
    let mut settings = json!({"size":request["size"],"width":request["width"],"height":request["height"],"leading":request["leading"]});
    let mut counts = BTreeMap::new();
    for row in items {
        let k = row["key"].as_str().context("missing layout coordinates")?;
        let full = row["text"].as_str().context("missing layout text")?;
        let (label, text) = split_label(full);
        settings["text"] = json!(text);
        let layout = preview(&settings).with_context(|| format!("{k} layout failed"))?;
        let pages = layout["pages"].as_array().context("preview pages missing")?;
        let mut warnings = inspect_breaks(pages);
        if let Some(prior) = counts.insert(k, pages.len())
            && prior != pages.len()
        {
            warnings.insert("dynamic address changes page count");
        }
        if let Some(before) = row["before"].as_str().filter(|b| *b != full) {
            settings["text"] = json!(split_label(before).1);
            if preview(&settings)?["pages"].as_array().map_or(0, Vec::len) < pages.len() {
                warnings.insert("edit increases page count");
            }
        }
        let missing: std::collections::BTreeSet<_> = full
            .chars()
            .filter(|c| !c.is_whitespace() && !*coverage.entry(*c).or_insert_with(|| face.glyph_index(*c).is_some()))
            .collect();
        let mut hard = !missing.is_empty();
        for name in label.split('／').filter(|s| !s.is_empty()) {
            settings["text"] = json!(name);
            let glyphs = preview(&settings)?;
            if glyphs["pages"].as_array().map_or(0, Vec::len) > 1
                || glyphs["pages"][0]
                    .as_array()
                    .is_some_and(|arr| arr.iter().any(|g| g[2] != 0))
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
