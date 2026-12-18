mod export_group;
pub use export_group::export_project;
mod resolve_text_codec;
use resolve_text_codec::resolve_text_codec;

mod profile;
pub use profile::{
    ExportFormat, ExportOptions, ExportReport, RubyMarkers, TextCodecChoice, TextProfile,
};
mod scenarios;
pub use scenarios::{
    clean_line, extract_macros, group_arg_literals, quoted_segments, split_leading_command,
    text_quoted_segments,
};
use scenarios::{
    decode_text, export_scenarios, group_literal_bytes, group_literals, looks_binary,
    output_rel_prefix, scenario_text_samples, text_literal_ok, window_payload,
};
pub(crate) use scenarios::{find_scenario_dirs, walk_files};
mod characters;
use characters::{export_characters, export_runtime_characters, extract_choice_rows};
mod translate;
pub use translate::{output_layout, summary, summary_translate};
use translate::{
    safe_name, sanitized_rel_path, write_csv, write_manifest, write_text, write_translate_json,
};

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use yu_format::codec::auto;
use yu_format::{yscm, ystb, ystl};
use yu_vfs::{DataSource, EntryKind, LookupKey};

use crate::json::{self, Value};
use crate::project::{Project, CODEC};
use crate::Failure;

const BOM: &[u8] = &[0xef, 0xbb, 0xbf];

const AUTO_SAMPLE_BYTES: usize = 64 * 1024;

const AUTO_SAMPLE_SCRIPTS: usize = 4;

fn read_required(source: &dyn DataSource, path: &str, _origin: &[u8]) -> Result<Vec<u8>, Failure> {
    let key = LookupKey::new(path.as_bytes(), CODEC)
        .map_err(|e| Failure::runtime(format!("lookup key {path} is invalid: {e}")))?;
    source
        .open(&key)
        .map_err(|e| Failure::missing(format!("the data source lacks {path}: {e}")))
}

fn read_optional(source: &dyn DataSource, path: &str) -> Result<Option<Vec<u8>>, Failure> {
    let key = LookupKey::new(path.as_bytes(), CODEC)
        .map_err(|e| Failure::runtime(format!("lookup key {path} is invalid: {e}")))?;
    match source.open(&key) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(diag) if diag.is_missing() => Ok(None),
        Err(diag) => Err(Failure::runtime(format!("failed to read {path}: {diag}"))),
    }
}

fn collect_scripts(source: &dyn DataSource) -> Result<Vec<u32>, Failure> {
    let key = LookupKey::new(b"ysbin", CODEC)
        .map_err(|e| Failure::runtime(format!("invalid ysbin lookup key: {e}")))?;
    let entries = source
        .list(&key)
        .map_err(|e| Failure::runtime(format!("failed to list ysbin: {e}")))?;
    let mut ids = Vec::new();
    for entry in entries {
        if !matches!(entry.kind, EntryKind::File) {
            continue;
        }
        let name = yu_format::Codec::Cp932.decode_lossy(&entry.name).0;
        let name: String = name.into_iter().collect();
        let Some(digits) = name
            .strip_prefix("yst")
            .and_then(|rest| rest.strip_suffix(".ybn"))
        else {
            continue;
        };
        if digits.len() == 5 && digits.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(id) = digits.parse::<u32>() {
                ids.push(id);
            }
        }
    }
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

type TextCodecDecision = (yu_format::Codec, String, Option<(f64, f64)>);

fn is_text_sample(bytes: &[u8]) -> bool {
    let high = bytes.iter().filter(|b| **b >= 0x80).count();
    high >= 4 && high * 100 >= bytes.len() * 30
}

fn samples_have_text(samples: &[Vec<u8>]) -> bool {
    samples
        .iter()
        .any(|sample| sample.iter().any(|b| *b >= 0x80))
}

fn trim_ascii(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !b.is_ascii_whitespace())
        .map(|i| i + 1)
        .unwrap_or(start);
    &bytes[start..end]
}

fn word_payload<'a>(group: &yu_format::Group, args: &'a [u8]) -> Option<&'a [u8]> {
    let window = group.windows.first()?;
    window_payload(&window.bytes, args)
}

fn is_scenario_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "scenario" || lower.ends_with("_scenario")
}

const CHARACTER_HEADER: [&str; 8] = [
    "variant",
    "table",
    "index",
    "display",
    "name",
    "script_id",
    "pc",
    "codec",
];

pub fn default_output_dir(project_root: &Path) -> PathBuf {
    project_root.join("export-text")
}
