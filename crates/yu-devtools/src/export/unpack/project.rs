use std::fs;
use std::fs::File;
use std::io::BufWriter;
use std::io::Write;
use std::path::Path;

use yu_engine::CliResult;
use yu_engine::Failure;
use yu_engine::project::Project;
use yu_engine::project::json_escape;
use yu_format::Codec as PathCodec;
use yu_vfs::LookupKey;

use crate::export::output;
use crate::export::unpack::Manifest;
use crate::export::unpack::UnpackOptions;
use crate::export::unpack::UnpackReport;
use crate::export::unpack::decode_name;
use crate::export::unpack::display_key;
use crate::export::unpack::encode_virtual_path;
use crate::export::unpack::safe_component;
use crate::export::unpack::walk::UnpackWalkOptions;
use crate::export::unpack::walk::walk;
use crate::export::unpack::write_file::write_file;

pub fn unpack_project(project: &Project, options: &UnpackOptions) -> CliResult<UnpackReport> {
    let source = project.open_source()?;
    let encoded = encode_virtual_path(&options.path, options.name_codec);
    let key = LookupKey::new(&encoded, PathCodec::Cp932)
        .map_err(|error| Failure::runtime(format!("invalid virtual path `{}`: {error}", options.path)))?;

    if let Some(out) = options.out_dir.as_deref() {
        if out.exists() {
            if !out.is_dir() {
                return Err(Failure::usage(format!(
                    "out-dir exists and is not a directory: {}",
                    out.display()
                )));
            }
            let non_empty = fs::read_dir(out)
                .map_err(|error| Failure::runtime(format!("failed to read out-dir {}: {error}", out.display())))?
                .next()
                .is_some();
            if non_empty && !options.force {
                return Err(Failure::usage(format!(
                    "out-dir is not empty: {}; pass --force to overwrite",
                    out.display()
                )));
            }
        } else {
            fs::create_dir_all(out)
                .map_err(|error| Failure::runtime(format!("failed to create out-dir {}: {error}", out.display())))?;
        }
    }

    let manifest_path = options.out_dir.as_ref().map(|out| out.join("unpack-manifest.jsonl"));
    let writer = match manifest_path.as_deref() {
        Some(path) => Some(BufWriter::new(File::create(path).map_err(|error| {
            Failure::runtime(format!("failed to create manifest {}: {error}", path.display()))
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
            UnpackWalkOptions {
                out_dir: options.out_dir.as_deref(),
                codec: options.name_codec,
                force: options.force,
                report: &mut report,
                manifest: &mut manifest,
            },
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
        fs::write(&summary_path, format!("{summary}\n"))
            .map_err(|error| Failure::runtime(format!("failed to write {}: {error}", summary_path.display())))?;
    }

    Ok(report)
}
