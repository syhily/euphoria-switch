mod unpack_project;
mod walk;
mod write_file;

use std::fs::File;
use std::fs::OpenOptions;
use std::fs::{self};
use std::io::BufWriter;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;

pub use unpack_project::unpack_project;
use walk::walk;
use write_file::write_file;
use yu_format::Codec as TextCodec;
use yu_vfs::Codec as PathCodec;
use yu_vfs::DataSource;
use yu_vfs::EntryKind;
use yu_vfs::LookupKey;

use crate::CliResult;
use crate::Failure;
use crate::output;
use crate::project::Project;
use crate::project::json_escape;

#[derive(Clone, Debug)]
pub struct UnpackOptions {
    pub path: String,
    pub out_dir: Option<PathBuf>,
    pub name_codec: TextCodec,
    pub force: bool,
}

impl Default for UnpackOptions {
    fn default() -> Self {
        Self {
            path: String::new(),
            out_dir: None,
            name_codec: TextCodec::Cp932,
            force: false,
        }
    }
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

pub fn parse_name_codec(value: Option<&str>) -> CliResult<TextCodec> {
    let Some(value) = value else {
        return Ok(TextCodec::Cp932);
    };
    let lowered = value.trim().to_ascii_lowercase();
    TextCodec::ALL
        .iter()
        .copied()
        .find(|codec| codec.as_str() == lowered)
        .ok_or_else(|| {
            Failure::usage(format!(
                "--name-codec accepts only {}; got `{value}`",
                TextCodec::ALL
                    .iter()
                    .map(|codec| codec.as_str())
                    .collect::<Vec<_>>()
                    .join("|")
            ))
        })
}

struct Manifest {
    writer: Option<BufWriter<File>>,
}

impl Manifest {
    fn record(&mut self, virtual_path: &str, kind: &str, size: Option<u64>, target: Option<&Path>, status: &str) {
        let Some(writer) = self.writer.as_mut() else {
            return;
        };
        let target = target
            .map(|path| format!("\"{}\"", json_escape(&path.to_string_lossy())))
            .unwrap_or_else(|| "null".to_string());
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

fn decode_name(bytes: &[u8], codec: TextCodec) -> String {
    codec
        .decode(bytes, bytes)
        .unwrap_or_else(|_| String::from_utf8_lossy(bytes).into_owned())
}

fn display_key(key: &LookupKey, codec: TextCodec) -> String {
    key.components()
        .iter()
        .map(|component| decode_name(component, codec))
        .collect::<Vec<_>>()
        .join("/")
}

fn encode_virtual_path(path: &str, codec: TextCodec) -> Vec<u8> {
    if codec == TextCodec::Utf8 {
        path.as_bytes().to_vec()
    } else {
        codec.encode_lossy(path)
    }
}

fn child_key(parent: &LookupKey, name: &[u8]) -> CliResult<LookupKey> {
    let mut raw = parent.as_bytes().to_vec();
    if !raw.is_empty() {
        raw.push(b'/');
    }
    raw.extend_from_slice(name);
    LookupKey::new(&raw, PathCodec::Cp932)
        .map_err(|error| Failure::runtime(format!("failed to build virtual path: {error}")))
}

fn list_target_name(name: &[u8], codec: TextCodec) -> CliResult<String> {
    let decoded = decode_name(name, codec);
    safe_component(&decoded).ok_or_else(|| {
        Failure::runtime(format!(
            "archive entry name cannot be written safely: {}",
            String::from_utf8_lossy(name)
        ))
    })
}
