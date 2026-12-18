use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn write_file(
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
