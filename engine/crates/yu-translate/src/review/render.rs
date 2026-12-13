use super::*;
use std::fmt::Write;

const TEMPLATE: &str = include_str!("../../assets/review.html");
macro_rules! bundle {($($file:literal),+) => {concat!($(include_str!(concat!("../../assets/",$file)),"\n"),+)}}
const CSS: &str = bundle!(
    "css/review.css",
    "css/edition.css",
    "css/workbench.css",
    "css/delivery.css",
    "css/guidance.css"
);
const JS: &str = bundle!(
    "js/record.js",
    "js/recovery.js",
    "js/layout.js",
    "js/blind.js",
    "js/reading.js",
    "js/fusion.js",
    "js/terms.js",
    "js/library.js",
    "js/notebook.js",
    "js/workbench.js",
    "js/inspector.js",
    "js/related.js",
    "js/quality.js",
    "js/delivery.js",
    "js/proof.js",
    "js/guidance.js",
    "js/voices.js",
    "js/revisions.js",
    "js/proposals.js",
    "js/review.js"
);
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

pub fn html(data: &Value) -> Result<Vec<u8>> {
    let scenes = data["scenes"].as_array().context("场景列表缺失")?;
    let mut tabs = String::new();
    let mut total = 0;
    for (i, s) in scenes.iter().enumerate() {
        let id = escape(s["id"].as_str().unwrap());
        let h = s["hLines"].as_u64().unwrap_or(0);
        let count = s["changeCount"].as_u64().unwrap_or(0);
        total += count;
        let badge = if h > 0 {
            format!(r#"<span class="h-badge" title="H 文本 {h} 行">H {h}</span>"#)
        } else {
            String::new()
        };
        writeln!(
            tabs,
            r#"<button type="button" role="tab" id="tab-{id}" data-scene="{id}" aria-selected="{}" tabindex="{}"><span class="tab-name">{id}{badge}</span><span class="tab-status">0/{count}</span></button>"#,
            i == 0,
            if i == 0 { 0 } else { -1 }
        )?;
    }
    let mut page = String::with_capacity(CSS.len() + JS.len() + tabs.len() + TEMPLATE.len());
    let mut rest = TEMPLATE;
    while let Some((prefix, tail)) = rest.split_once("{{") {
        page.push_str(prefix);
        let (name, next) = tail.split_once("}}").context("模板标记不完整")?;
        rest = next;
        match name {
            "CSS" => page.push_str(CSS),
            "JS" => page.push_str(JS),
            "DATA" => {
                let mut bytes = ScriptSafe(page.into_bytes());
                serde_json::to_writer(&mut bytes, data)?;
                page = String::from_utf8(bytes.0)?;
            }
            "TABS" => page.push_str(&tabs),
            "TITLE" => page.push_str(&escape(data["title"].as_str().unwrap())),
            "BASE" => page.push_str(&escape(data["base"].as_str().unwrap())),
            "BASE_COMMIT" => page.push_str(&data["baseCommit"].as_str().unwrap()[..12]),
            "SCENE_COUNT" => write!(page, "{}", scenes.len())?,
            "CHANGE_COUNT" => write!(page, "{total}")?,
            "FIRST_SCENE_ID" => write!(
                page,
                "tab-{}",
                escape(data["scenes"][0]["id"].as_str().unwrap_or_default())
            )?,
            _ => bail!("未知模板标记 {name}"),
        }
    }
    page.push_str(rest);
    Ok(page.into_bytes())
}

/// JSON as it goes into a `<script>`: `&`, `<`, `>` and the two line separators are written as
/// `\u` escapes on the way out, so the document is never rewritten once per character.
struct ScriptSafe(Vec<u8>);

impl std::io::Write for ScriptSafe {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut plain = 0;
        let mut i = 0;
        while i < buf.len() {
            let (escape, len): (&[u8], usize) = match buf[i] {
                b'&' => (b"\\u0026", 1),
                b'<' => (b"\\u003c", 1),
                b'>' => (b"\\u003e", 1),
                0xe2 if buf[i..].starts_with(&[0xe2, 0x80, 0xa8]) => (b"\\u2028", 3),
                0xe2 if buf[i..].starts_with(&[0xe2, 0x80, 0xa9]) => (b"\\u2029", 3),
                _ => {
                    i += 1;
                    continue;
                }
            };
            self.0.extend_from_slice(&buf[plain..i]);
            self.0.extend_from_slice(escape);
            i += len;
            plain = i;
        }
        self.0.extend_from_slice(&buf[plain..]);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
