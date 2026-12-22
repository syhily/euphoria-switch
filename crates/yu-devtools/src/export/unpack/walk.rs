use std::fs;
use std::path::Path;

use yu_engine::CliResult;
use yu_engine::Failure;
use yu_format::Codec as TextCodec;
use yu_vfs::DataSource;
use yu_vfs::EntryKind;
use yu_vfs::LookupKey;

use crate::export::output;
use crate::export::unpack::Manifest;
use crate::export::unpack::UnpackReport;
use crate::export::unpack::child_key;
use crate::export::unpack::display_key;
use crate::export::unpack::list_target_name;
use crate::export::unpack::write_file::write_file;

pub(super) struct UnpackWalkOptions<'a> {
    pub out_dir: Option<&'a Path>,
    pub codec: TextCodec,
    pub force: bool,
    pub report: &'a mut UnpackReport,
    pub manifest: &'a mut Manifest,
}

pub(super) fn walk(
    source: &dyn DataSource,
    key: &LookupKey,
    rel: &Path,
    params: UnpackWalkOptions<'_>,
) -> CliResult<()> {
    let UnpackWalkOptions {
        out_dir,
        codec,
        force,
        report,
        manifest,
    } = params;
    let entries = source
        .list(key)
        .map_err(|error| Failure::runtime(format!("failed to list {}: {error}", display_key(key, codec))))?;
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
                if let Some(target) = target.as_deref()
                    && let Err(error) = fs::create_dir_all(target)
                {
                    report.failed += 1;
                    status = "mkdir-error";
                    if report.errors.len() < 100 {
                        report.errors.push(format!("{virtual_path}: mkdir failed: {error}"));
                    }
                }
                manifest.record(&virtual_path, "dir", None, target.as_deref(), status);
                if (status == "ok" || out_dir.is_none())
                    && let Err(error) = walk(
                        source,
                        &child,
                        &child_rel,
                        UnpackWalkOptions {
                            out_dir,
                            codec,
                            force,
                            report,
                            manifest,
                        },
                    )
                {
                    report.failed += 1;
                    if report.errors.len() < 100 {
                        report.errors.push(error.message);
                    }
                }
            }
            EntryKind::File => {
                if out_dir.is_none() {
                    report.listed += 1;
                }
                let target = out_dir.map(|root| root.join(&child_rel));
                if let Some(target) = target.as_deref() {
                    write_file(source, &child, &virtual_path, target, force, report, manifest);
                } else {
                    manifest.record(&virtual_path, "file", entry.size, None, "listed");
                    output::line(format!(
                        "file\t{}\t{}",
                        entry.size.map_or_else(|| "-".to_string(), |size| size.to_string()),
                        virtual_path
                    ));
                }
            }
        }
    }
    Ok(())
}
