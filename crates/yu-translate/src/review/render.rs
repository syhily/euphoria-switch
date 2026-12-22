use std::fmt::Write;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use serde_json::Value;

use crate::review::bundle::inline_css;
use crate::review::bundle::js_modules_json;

const TEMPLATE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/review.html"));

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

pub(super) fn html(data: &Value, offline: bool) -> Result<Vec<u8>> {
    let scenes = data["scenes"].as_array().context("missing scene list")?;
    let mut tabs = String::new();
    let mut total = 0;
    for (i, s) in scenes.iter().enumerate() {
        let id = escape(s["id"].as_str().unwrap_or_default());
        let h = s["hLines"].as_u64().unwrap_or(0);
        let h_review = s["hReview"].as_bool().unwrap_or(false);
        let count = s["changeCount"].as_u64().unwrap_or(0);
        total += count;
        let badge = if h_review && h > 0 {
            format!(r#"<span class="h-badge" title="H 场景（命中 H 词法参考 {h} 行）">H {h}</span>"#)
        } else if h_review {
            r#"<span class="h-badge" title="H 场景">H</span>"#.to_string()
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
    let mut page = String::with_capacity(TEMPLATE.len() + tabs.len() + 256_000);
    let mut rest = TEMPLATE;
    while let Some((prefix, tail)) = rest.split_once("{{") {
        page.push_str(prefix);
        let (name, next) = tail.split_once("}}").context("incomplete template marker")?;
        rest = next;
        match name {
            "DATA" => {
                let mut bytes = ScriptSafe(page.into_bytes());
                serde_json::to_writer(&mut bytes, data)?;
                page = String::from_utf8(bytes.0)?;
            }
            "TABS" => page.push_str(&tabs),
            "TITLE" => page.push_str(&escape(data["title"].as_str().unwrap_or_default())),
            "BASE" => page.push_str(&escape(data["base"].as_str().unwrap_or_default())),
            "BASE_COMMIT" => {
                let commit = data["baseCommit"].as_str().unwrap_or_default();
                let short: String = commit.chars().take(12).collect();
                page.push_str(&short);
            }
            "SCENE_COUNT" => write!(page, "{}", scenes.len())?,
            "CHANGE_COUNT" => write!(page, "{total}")?,
            "FIRST_SCENE_ID" => write!(
                page,
                "tab-{}",
                escape(data["scenes"][0]["id"].as_str().unwrap_or_default())
            )?,
            _ => bail!("unknown template marker {name}"),
        }
    }
    page.push_str(rest);
    if offline {
        page = inline_page(&page);
    }
    Ok(page.into_bytes())
}

fn inline_page(page: &str) -> String {
    let css = inline_css().unwrap_or_default();
    let with_style = page.replacen(
        r#"<link rel="stylesheet" href="/assets/css/main.css">"#,
        &format!("<style>\n{css}\n</style>"),
        1,
    );
    let mut modules_json = String::new();
    serde_json::to_writer(&mut ScriptSafeBuf(&mut modules_json), &js_modules_json()).unwrap_or_default();
    let boot = format!(
        r#"<script id="yu-modules" type="application/json">{modules_json}</script>
<script>
const sources = JSON.parse(document.getElementById("yu-modules").textContent);
const names = Object.keys(sources);
const urls = {{}};
for (const name of names) {{
  const code = sources[name].replace(/(["'])\.\/([A-Za-z0-9_-]+\.js)\1/g, "$1yu-mod/$2$1");
  urls[name] = URL.createObjectURL(new Blob([code], {{ type: "text/javascript" }}));
}}
const mapEl = document.createElement("script");
mapEl.type = "importmap";
mapEl.textContent = JSON.stringify({{ imports: Object.fromEntries(names.map(name => ["yu-mod/" + name, urls[name]])) }});
document.head.appendChild(mapEl);
import(urls["main.js"]);
</script>"#
    );
    with_style.replacen(r#"<script type="module" src="/assets/js/main.js"></script>"#, &boot, 1)
}

struct ScriptSafeBuf<'a>(&'a mut String);

impl std::io::Write for ScriptSafeBuf<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let text = std::str::from_utf8(buf).map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidData))?;
        let escaped = text
            .replace('&', r"\u0026")
            .replace('<', r"\u003c")
            .replace('>', r"\u003e")
            .replace('\u{2028}', r"\u2028")
            .replace('\u{2029}', r"\u2029");
        self.0.push_str(&escaped);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::inline_page;

    #[test]
    fn offline_html_inlines_style_and_native_module_map() {
        let page = r#"<link rel="stylesheet" href="/assets/css/main.css">
<script type="module" src="/assets/js/main.js"></script>"#;
        let out = inline_page(page);
        assert!(out.contains("<style>"));
        assert!(out.contains(r#"id="yu-modules""#));
        assert!(out.contains("importmap"));
        assert!(!out.contains(r#"src="/assets/"#));
    }
}
