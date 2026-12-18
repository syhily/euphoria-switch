mod store;
pub use store::Store;

use super::model::{Choices, Scene};
use super::*;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::Path;

pub fn canonical(value: &Value, ascii: bool) -> String {
    fn append(v: &Value, s: &mut String, ascii: bool) {
        use std::fmt::Write;
        match v {
            Value::Object(map) => {
                s.push('{');
                for (i, (k, v)) in map.iter().enumerate() {
                    if i > 0 {
                        s.push_str(", ");
                    }
                    append(&json!(k), s, ascii);
                    s.push_str(": ");
                    append(v, s, ascii);
                }
                s.push('}');
            }
            Value::Array(arr) => {
                s.push('[');
                for (i, v) in arr.iter().enumerate() {
                    if i > 0 {
                        s.push_str(", ");
                    }
                    append(v, s, ascii);
                }
                s.push(']');
            }
            _ => {
                let raw = v.to_string();
                if ascii {
                    for c in raw.encode_utf16() {
                        if c >= 127 {
                            write!(s, "\\u{c:04x}").unwrap();
                        } else {
                            s.push(c as u8 as char);
                        }
                    }
                } else {
                    s.push_str(&raw);
                }
            }
        }
    }
    let mut out = String::new();
    append(value, &mut out, ascii);
    out
}

pub fn signature(
    key: &str,
    before: Option<&Value>,
    after: Option<&Value>,
    japanese: Option<&str>,
    offer: Option<&Value>,
) -> String {
    let null = Value::Null;
    let mut out = String::with_capacity(1024);
    out.push_str("[{\"after\": ");
    write_ascii(after.unwrap_or(&null), &mut out);
    out.push_str(", \"before\": ");
    write_ascii(before.unwrap_or(&null), &mut out);
    out.push_str(", \"key\": ");
    text(key, &mut out);
    out.push_str("}, ");
    match japanese {
        Some(jp) => text(jp, &mut out),
        None => out.push_str("null"),
    }
    if let Some(detail) = offer {
        out.push_str(", ");
        write_ascii(detail, &mut out);
    }
    out.push(']');
    out
}

fn write_ascii(value: &Value, out: &mut String) {
    use std::fmt::Write;
    match value {
        Value::Object(map) => {
            out.push('{');
            for (i, (k, v)) in map.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                text(k, out);
                out.push_str(": ");
                write_ascii(v, out);
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (i, v) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_ascii(v, out);
            }
            out.push(']');
        }
        Value::String(text) => self::text(text, out),
        other => {
            let _ = write!(out, "{other}");
        }
    }
}

fn text(text: &str, out: &mut String) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut units = [0u16; 2];
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{09}' => out.push_str("\\t"),
            '\u{0A}' => out.push_str("\\n"),
            '\u{0C}' => out.push_str("\\f"),
            '\u{0D}' => out.push_str("\\r"),
            c if (c as u32) < 0x20 => {
                out.push_str("\\u00");
                let c = c as u8;
                out.push(HEX[(c >> 4) as usize] as char);
                out.push(HEX[(c & 15) as usize] as char);
            }
            c if (c as u32) < 0x7f => out.push(c),
            c => {
                for unit in c.encode_utf16(&mut units) {
                    out.push_str("\\u");
                    for shift in [12, 8, 4, 0] {
                        out.push(HEX[((*unit >> shift) & 15) as usize] as char);
                    }
                }
            }
        }
    }
    out.push('"');
}

pub fn serialize(rows: &[Value]) -> Vec<u8> {
    let mut s = String::new();
    for row in rows {
        s.push_str(&canonical(row, false));
        s.push('\n');
    }
    s.into_bytes()
}
pub fn optional(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
pub fn write(path: &Path, data: Option<&[u8]>) -> Result<()> {
    let Some(bytes) = data else {
        if path.exists() {
            fs::remove_file(path)?;
        }
        return Ok(());
    };
    let parent = path.parent().context("invalid output path")?;
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    if let Ok(meta) = path.metadata() {
        file.as_file().set_permissions(meta.permissions())?;
    }
    file.write_all(bytes)?;
    file.persist(path)?;
    Ok(())
}
fn save(path: &Path, data: &Value, always: bool) -> Result<()> {
    if path.exists() {
        let folder = path.parent().unwrap().join("backups");
        fs::create_dir_all(&folder)?;
        let prefix = format!("{}-", path.file_stem().unwrap().to_string_lossy());
        let mut files: Vec<_> = fs::read_dir(&folder)?
            .filter_map(|f| f.ok())
            .map(|f| f.path())
            .filter(|f| {
                f.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with(&prefix)
            })
            .collect();
        files.sort();
        if always
            || files
                .last()
                .and_then(|p| p.metadata().ok()?.modified().ok()?.elapsed().ok())
                .is_none_or(|v| v.as_secs() >= 600)
        {
            fs::copy(
                path,
                folder.join(format!(
                    "{prefix}{}.json",
                    time::OffsetDateTime::now_utc().unix_timestamp_nanos()
                )),
            )?;
            for file in files.iter().rev().skip(19) {
                fs::remove_file(file)?;
            }
        }
    }
    write(path, Some(&serde_json::to_vec(data)?))
}
fn read(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(
        &optional(path)?.unwrap_or_else(|| b"{}".to_vec()),
    )?)
}
fn local(root: &Path, name: &str) -> Result<PathBuf> {
    let p = root.join(".translation-review").join(name);
    let old = root.join("target/review").join(name);
    if !p.exists() && old.is_file() {
        save(&p, &read(&old)?, false)?;
    }
    Ok(p)
}
