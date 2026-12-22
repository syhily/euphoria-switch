mod project;
mod walk;
mod write_file;

use std::fs::File;
use std::io::BufWriter;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;

pub use project::unpack_project;
use yu_engine::CliResult;
use yu_engine::Failure;
use yu_engine::project::json_escape;
use yu_vfs::LookupKey;

#[derive(Clone, Debug, Default)]
pub struct UnpackOptions {
    pub path: String,
    pub out_dir: Option<PathBuf>,
    pub force: bool,
}

#[derive(Clone, Debug, Default)]
pub struct UnpackReport {
    pub source: String,
    pub listed: u64,
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub skipped: u64,
    pub failed: u64,
    pub errors: Vec<String>,
}

struct Manifest {
    writer: Option<BufWriter<File>>,
}

impl Manifest {
    fn record(&mut self, virtual_path: &str, kind: &str, size: Option<u64>, target: Option<&Path>, status: &str) {
        let Some(writer) = self.writer.as_mut() else {
            return;
        };
        let target = target.map_or_else(
            || "null".to_string(),
            |path| format!("\"{}\"", json_escape(&path.to_string_lossy())),
        );
        let size = size.map_or_else(|| "null".to_string(), |value| value.to_string());
        let _ = writeln!(
            writer,
            "{{\"path\":\"{}\",\"kind\":\"{kind}\",\"size\":{size},\"target\":{target},\"status\":\"{status}\"}}",
            json_escape(virtual_path)
        );
    }
}

pub fn safe_component(name: &str) -> Option<String> {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => out.push('_'),
            ch if ch.is_control() => out.push('_'),
            ch => out.push(ch),
        }
    }
    let trimmed = out.trim_end_matches([' ', '.']);
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return None;
    }
    let stem = trimmed
        .split('.')
        .next()
        .unwrap_or(trimmed)
        .trim_start()
        .to_ascii_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    Some(if reserved {
        format!("_{trimmed}")
    } else {
        trimmed.to_string()
    })
}

fn decode_name(bytes: &[u8]) -> String {
    yu_format::codec::decode(bytes, bytes).unwrap_or_else(|_| String::from_utf8_lossy(bytes).into_owned())
}

fn display_key(key: &LookupKey) -> String {
    key.components()
        .iter()
        .map(|component| decode_name(component))
        .collect::<Vec<_>>()
        .join("/")
}

fn encode_virtual_path(path: &str) -> Vec<u8> {
    path.as_bytes().to_vec()
}

fn child_key(parent: &LookupKey, name: &[u8]) -> CliResult<LookupKey> {
    let mut raw = parent.as_bytes().to_vec();
    if !raw.is_empty() {
        raw.push(b'/');
    }
    raw.extend_from_slice(name);
    LookupKey::new(&raw).map_err(|error| Failure::runtime(format!("failed to build virtual path: {error}")))
}

fn list_target_name(name: &[u8]) -> CliResult<String> {
    let decoded = decode_name(name);
    safe_component(&decoded).ok_or_else(|| {
        Failure::runtime(format!(
            "archive entry name cannot be written safely: {}",
            String::from_utf8_lossy(name)
        ))
    })
}
