use anyhow::Context;
use anyhow::Result;
use serde_json::Value;

macro_rules! js_sources {
    ($($name:literal => $path:literal),* $(,)?) => {
        fn js_source(name: &str) -> Option<&'static str> {
            match name {
                $($name => Some(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/js/", $path))),)*
                _ => None,
            }
        }
        fn js_all() -> &'static [(&'static str, &'static str)] {
            &[$(($name, include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/js/", $path)))),*]
        }
    };
}

js_sources! {
    "main.js" => "main.js",
    "blind.js" => "blind.js",
    "chains.js" => "chains.js",
    "delivery.js" => "delivery.js",
    "fusion.js" => "fusion.js",
    "guidance.js" => "guidance.js",
    "inspector.js" => "inspector.js",
    "layout.js" => "layout.js",
    "library.js" => "library.js",
    "notebook.js" => "notebook.js",
    "proof.js" => "proof.js",
    "proposals.js" => "proposals.js",
    "quality.js" => "quality.js",
    "reading.js" => "reading.js",
    "record.js" => "record.js",
    "recovery.js" => "recovery.js",
    "related.js" => "related.js",
    "review.js" => "review.js",
    "revisions.js" => "revisions.js",
    "select.js" => "select.js",
    "terms.js" => "terms.js",
    "vlist.js" => "vlist.js",
    "voices.js" => "voices.js",
    "workbench.js" => "workbench.js",
}

macro_rules! css_sources {
    ($($name:literal => $path:literal),* $(,)?) => {
        fn css_source(name: &str) -> Option<&'static str> {
            match name {
                $($name => Some(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/css/", $path))),)*
                _ => None,
            }
        }
    };
}

css_sources! {
    "main.css" => "main.css",
    "tokens.css" => "tokens.css",
    "review.css" => "review.css",
    "edition.css" => "edition.css",
    "workbench.css" => "workbench.css",
    "delivery.css" => "delivery.css",
    "guidance.css" => "guidance.css",
    "routes.css" => "routes.css",
    "select.css" => "select.css",
    "themes.css" => "themes.css",
}

pub(super) fn asset(path: &str) -> Option<(&'static str, &'static str)> {
    let (mime, rest) = path.strip_prefix("js/").map_or_else(
        || path.strip_prefix("css/").map(|r| ("text/css; charset=utf-8", r)),
        |r| Some(("text/javascript; charset=utf-8", r)),
    )?;
    if rest.contains("..")
        || rest.contains('/')
        || !rest.ends_with(if mime.starts_with("text/javascript") {
            ".js"
        } else {
            ".css"
        })
    {
        return None;
    }
    if mime.starts_with("text/javascript") {
        js_source(rest).map(|src| (mime, src))
    } else {
        css_source(rest).map(|src| (mime, src))
    }
}

pub(super) fn inline_css() -> Result<String> {
    let mut out = String::new();
    visit_css("main.css", &mut std::collections::BTreeSet::new(), &mut out)?;
    Ok(out)
}

fn visit_css(name: &str, emitted: &mut std::collections::BTreeSet<String>, out: &mut String) -> Result<()> {
    if emitted.contains(name) {
        return Ok(());
    }
    let raw = css_source(name).with_context(|| format!("missing CSS module {name}"))?;
    let mut last = 0usize;
    for (import_name, start, end) in find_css_imports(raw) {
        visit_css(&import_name, emitted, out)?;
        out.push_str(&raw[last..start]);
        last = end;
    }
    emitted.insert(name.to_owned());
    out.push_str(&raw[last..]);
    out.push('\n');
    Ok(())
}

fn find_css_imports(src: &str) -> Vec<(String, usize, usize)> {
    let mut out = Vec::new();
    let b = src.as_bytes();
    let mut i = 0usize;
    while i + 7 < b.len() {
        if src.get(i..).is_some_and(|s| s.starts_with("@import")) {
            let mut j = i + 7;
            while j < b.len() && b[j].is_ascii_whitespace() {
                j += 1;
            }
            if src.get(j..).is_some_and(|s| s.starts_with("url(")) {
                j += 4;
                while j < b.len() && b[j].is_ascii_whitespace() {
                    j += 1;
                }
            }
            if j < b.len() && (b[j] == b'"' || b[j] == b'\'') {
                let q = b[j];
                j += 1;
                let path_start = j;
                while j < b.len() && b[j] != q {
                    j += 1;
                }
                let rel = src.get(path_start..j).unwrap_or("").trim_start_matches("./");
                let name = rel.strip_prefix("css/").unwrap_or(rel).to_owned();
                let mut end = j.saturating_add(1);
                while end < b.len() && b[end] != b';' && b[end] != b'\n' {
                    end += 1;
                }
                if end < b.len() && b[end] == b';' {
                    end += 1;
                }
                out.push((name, i, end));
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out
}

pub(super) fn js_modules_json() -> Value {
    let mut modules = serde_json::Map::new();
    for (name, src) in js_all() {
        modules.insert((*name).to_owned(), Value::String((*src).to_owned()));
    }
    Value::Object(modules)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::asset;
    use super::css_source;
    use super::inline_css;
    use super::js_all;
    use super::js_source;

    #[test]
    fn modules_and_assets_resolve() {
        assert!(js_source("main.js").is_some());
        for (name, src) in js_all() {
            if *name != "main.js" {
                assert!(src.contains("export"), "{name} must export ESM bindings");
            }
        }
        assert!(asset("js/main.js").is_some());
        assert!(asset("css/main.css").is_some());
        assert!(asset("../Cargo.toml").is_none());
        assert!(asset("js/../Cargo.toml").is_none());
        assert!(asset("js/nested/mod.js").is_none());
        let inline = inline_css().unwrap();
        assert!(!inline.contains("@import"));
        assert!(inline.contains("--paper:"));
    }

    #[test]
    fn css_variables_are_centralized() {
        for name in [
            "review.css",
            "edition.css",
            "workbench.css",
            "delivery.css",
            "guidance.css",
            "routes.css",
            "select.css",
            "themes.css",
        ] {
            let raw = css_source(name).unwrap();
            for line in raw.lines() {
                let code = line.split(':').next().unwrap_or("").trim();
                assert!(
                    !code.starts_with("--"),
                    "custom property definition outside tokens.css in {name}: {line}"
                );
            }
        }
    }
}
