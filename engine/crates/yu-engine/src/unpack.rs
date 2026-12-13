use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use yu_format::Codec as TextCodec;
use yu_vfs::{Codec as PathCodec, DataSource, EntryKind, LookupKey};

use crate::project::{json_escape, Project};
use crate::{output, CliResult, Failure};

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
    fn record(
        &mut self,
        virtual_path: &str,
        kind: &str,
        size: Option<u64>,
        target: Option<&Path>,
        status: &str,
    ) {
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
        codec.encode_lossy(path, path.as_bytes())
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

#[allow(clippy::too_many_arguments)]
fn write_file(
    source: &dyn DataSource,
    key: &LookupKey,
    virtual_path: &str,
    target: &Path,
    force: bool,
    report: &mut UnpackReport,
    manifest: &mut Manifest,
) {
    let data = match source.open(key) {
        Ok(data) => data,
        Err(error) => {
            report.failed += 1;
            if report.errors.len() < 100 {
                report
                    .errors
                    .push(format!("{virtual_path}: read failed: {error}"));
            }
            manifest.record(virtual_path, "file", None, Some(target), "read-error");
            return;
        }
    };
    if target.exists() && !force {
        report.skipped += 1;
        manifest.record(
            virtual_path,
            "file",
            Some(data.len() as u64),
            Some(target),
            "exists",
        );
        return;
    }
    if let Some(parent) = target.parent() {
        if let Err(error) = fs::create_dir_all(parent) {
            report.failed += 1;
            if report.errors.len() < 100 {
                report
                    .errors
                    .push(format!("{virtual_path}: mkdir failed: {error}"));
            }
            manifest.record(
                virtual_path,
                "file",
                Some(data.len() as u64),
                Some(target),
                "mkdir-error",
            );
            return;
        }
    }
    let mut options = OpenOptions::new();
    options.write(true).create(true);
    if force {
        options.truncate(true);
    } else {
        options.create_new(true);
    }
    match options.open(target) {
        Ok(mut file) => match file.write_all(&data) {
            Ok(()) => {
                report.files += 1;
                report.bytes += data.len() as u64;
                manifest.record(
                    virtual_path,
                    "file",
                    Some(data.len() as u64),
                    Some(target),
                    "ok",
                );
            }
            Err(error) => {
                report.failed += 1;
                if report.errors.len() < 100 {
                    report
                        .errors
                        .push(format!("{virtual_path}: write failed: {error}"));
                }
                manifest.record(
                    virtual_path,
                    "file",
                    Some(data.len() as u64),
                    Some(target),
                    "write-error",
                );
            }
        },
        Err(error) => {
            report.failed += 1;
            if report.errors.len() < 100 {
                report
                    .errors
                    .push(format!("{virtual_path}: create failed: {error}"));
            }
            manifest.record(
                virtual_path,
                "file",
                Some(data.len() as u64),
                Some(target),
                "create-error",
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn walk(
    source: &dyn DataSource,
    key: &LookupKey,
    rel: &Path,
    out_dir: Option<&Path>,
    codec: TextCodec,
    force: bool,
    report: &mut UnpackReport,
    manifest: &mut Manifest,
) -> CliResult<()> {
    let entries = source.list(key).map_err(|error| {
        Failure::runtime(format!(
            "failed to list {}: {error}",
            display_key(key, codec)
        ))
    })?;
    for entry in entries {
        let name = match list_target_name(&entry.name, codec) {
            Ok(name) => name,
            Err(error) => {
                report.skipped += 1;
                if report.errors.len() < 100 {
                    report.errors.push(error.message);
                }
                continue;
            }
        };
        let child = child_key(key, &entry.name)?;
        let child_rel = rel.join(&name);
        let virtual_path = display_key(&child, codec);
        match entry.kind {
            EntryKind::Dir => {
                report.dirs += 1;
                let target = out_dir.map(|root| root.join(&child_rel));
                let mut status = if out_dir.is_some() { "ok" } else { "listed" };
                if let Some(target) = target.as_deref() {
                    if let Err(error) = fs::create_dir_all(target) {
                        report.failed += 1;
                        status = "mkdir-error";
                        if report.errors.len() < 100 {
                            report
                                .errors
                                .push(format!("{virtual_path}: mkdir failed: {error}"));
                        }
                    }
                }
                manifest.record(&virtual_path, "dir", None, target.as_deref(), status);
                if status == "ok" || out_dir.is_none() {
                    if let Err(error) = walk(
                        source, &child, &child_rel, out_dir, codec, force, report, manifest,
                    ) {
                        report.failed += 1;
                        if report.errors.len() < 100 {
                            report.errors.push(error.message);
                        }
                    }
                }
            }
            EntryKind::File => {
                if out_dir.is_none() {
                    report.listed += 1;
                }
                let target = out_dir.map(|root| root.join(&child_rel));
                if let Some(target) = target.as_deref() {
                    write_file(
                        source,
                        &child,
                        &virtual_path,
                        target,
                        force,
                        report,
                        manifest,
                    );
                } else {
                    manifest.record(&virtual_path, "file", entry.size, None, "listed");
                    output::line(format!(
                        "file\t{}\t{}",
                        entry
                            .size
                            .map_or_else(|| "-".to_string(), |size| size.to_string()),
                        virtual_path
                    ));
                }
            }
        }
    }
    Ok(())
}

pub fn unpack_project(project: &Project, options: &UnpackOptions) -> CliResult<UnpackReport> {
    let source = project.open_source()?;
    let encoded = encode_virtual_path(&options.path, options.name_codec);
    let key = LookupKey::new(&encoded, PathCodec::Cp932).map_err(|error| {
        Failure::runtime(format!("invalid virtual path `{}`: {error}", options.path))
    })?;

    if let Some(out) = options.out_dir.as_deref() {
        if out.exists() {
            if !out.is_dir() {
                return Err(Failure::usage(format!(
                    "out-dir exists and is not a directory: {}",
                    out.display()
                )));
            }
            let non_empty = fs::read_dir(out)
                .map_err(|error| {
                    Failure::runtime(format!("failed to read out-dir {}: {error}", out.display()))
                })?
                .next()
                .is_some();
            if non_empty && !options.force {
                return Err(Failure::usage(format!(
                    "out-dir is not empty: {}; pass --force to overwrite",
                    out.display()
                )));
            }
        } else {
            fs::create_dir_all(out).map_err(|error| {
                Failure::runtime(format!(
                    "failed to create out-dir {}: {error}",
                    out.display()
                ))
            })?;
        }
    }

    let manifest_path = options
        .out_dir
        .as_ref()
        .map(|out| out.join("unpack-manifest.jsonl"));
    let writer = match manifest_path.as_deref() {
        Some(path) => Some(BufWriter::new(File::create(path).map_err(|error| {
            Failure::runtime(format!(
                "failed to create manifest {}: {error}",
                path.display()
            ))
        })?)),
        None => None,
    };
    let mut manifest = Manifest { writer };
    let mut report = UnpackReport {
        source: source.source_name().to_string(),
        ..UnpackReport::default()
    };

    match source.list(&key) {
        Ok(_) => walk(
            source.as_ref(),
            &key,
            Path::new(""),
            options.out_dir.as_deref(),
            options.name_codec,
            options.force,
            &mut report,
            &mut manifest,
        )?,
        Err(list_error) => {
            let data = source.open(&key).map_err(|open_error| {
                Failure::runtime(format!(
                    "`{}` is neither a directory ({list_error}) nor a file ({open_error})",
                    options.path
                ))
            })?;
            if let Some(out) = options.out_dir.as_deref() {
                let file_name = key
                    .file_name()
                    .map(|name| decode_name(name, options.name_codec))
                    .and_then(|name| safe_component(&name))
                    .unwrap_or_else(|| "entry.bin".to_string());
                let target = out.join(file_name);
                write_file(
                    source.as_ref(),
                    &key,
                    &display_key(&key, options.name_codec),
                    &target,
                    options.force,
                    &mut report,
                    &mut manifest,
                );
            } else {
                report.listed = 1;
                output::line(format!(
                    "file\t{}\t{}",
                    data.len(),
                    display_key(&key, options.name_codec)
                ));
                manifest.record(
                    &display_key(&key, options.name_codec),
                    "file",
                    Some(data.len() as u64),
                    None,
                    "listed",
                );
            }
        }
    }

    if let Some(writer) = manifest.writer.as_mut() {
        writer.flush().ok();
    }

    if let Some(out) = options.out_dir.as_deref() {
        let root_display = project.root().to_string_lossy();
        let summary = format!(
            "{{\"schema\":\"yuris-unpack-1\",\"root\":\"{}\",\"source\":\"{}\",\"path\":\"{}\",\
             \"out\":\"{}\",\"name_codec\":\"{}\",\"listed\":{},\"files\":{},\"dirs\":{},\
             \"bytes\":{},\"skipped\":{},\"failed\":{},\"errors\":[{}]}}",
            json_escape(&root_display),
            json_escape(&report.source),
            json_escape(&options.path),
            json_escape(&out.to_string_lossy()),
            options.name_codec.as_str(),
            report.listed,
            report.files,
            report.dirs,
            report.bytes,
            report.skipped,
            report.failed,
            report
                .errors
                .iter()
                .map(|error| format!("\"{}\"", json_escape(error)))
                .collect::<Vec<_>>()
                .join(",")
        );
        let summary_path = out.join("unpack-summary.json");
        fs::write(&summary_path, format!("{summary}\n")).map_err(|error| {
            Failure::runtime(format!(
                "failed to write {}: {error}",
                summary_path.display()
            ))
        })?;
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_component_strips_windows_unsafe_chars() {
        assert_eq!(safe_component("a:b*c?.txt").as_deref(), Some("a_b_c_.txt"));
        assert_eq!(safe_component("..").as_deref(), None);
        assert_eq!(safe_component(" CON ").as_deref(), Some("_ CON"));
    }

    #[test]
    fn safe_component_keeps_japanese_names() {
        assert_eq!(
            safe_component("キャラ名定義.txt").as_deref(),
            Some("キャラ名定義.txt")
        );
    }

    #[test]
    fn parse_name_codec_validates_values() {
        assert_eq!(parse_name_codec(None).unwrap(), TextCodec::Cp932);
        assert_eq!(parse_name_codec(Some("gbk")).unwrap(), TextCodec::Gbk);
        assert_eq!(parse_name_codec(Some("utf8")).unwrap(), TextCodec::Utf8);
        assert!(parse_name_codec(Some("unknown")).is_err());
    }
}
