mod characters;
mod output;
mod profile;
mod project;
mod scenarios;
mod translate;
pub mod unpack;

pub use profile::ExportFormat;
pub use profile::ExportOptions;
pub use profile::ExportReport;
pub use profile::RubyMarkers;
pub use profile::TextProfile;
pub use project::export_project;
pub use scenarios::clean_line;
pub use scenarios::extract_macros;
pub use scenarios::group_arg_literals;
pub use scenarios::quoted_segments;
pub use scenarios::split_leading_command;
pub use scenarios::text_quoted_segments;
pub use translate::summary;
use yu_engine::Failure;
use yu_engine::project::CODEC;
use yu_vfs::DataSource;
use yu_vfs::EntryKind;
use yu_vfs::LookupKey;

const BOM: &[u8] = &[0xef, 0xbb, 0xbf];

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
    let key =
        LookupKey::new(b"ysbin", CODEC).map_err(|e| Failure::runtime(format!("invalid ysbin lookup key: {e}")))?;
    let entries = source
        .list(&key)
        .map_err(|e| Failure::runtime(format!("failed to list ysbin: {e}")))?;
    let mut ids = Vec::new();
    for entry in entries {
        if !matches!(entry.kind, EntryKind::File) {
            continue;
        }
        let name = yu_format::Codec.decode_lossy(&entry.name).0;
        let name: String = name.into_iter().collect();
        let Some(digits) = name.strip_prefix("yst").and_then(|rest| rest.strip_suffix(".ybn")) else {
            continue;
        };
        if digits.len() == 5
            && digits.bytes().all(|b| b.is_ascii_digit())
            && let Ok(id) = digits.parse::<u32>()
        {
            ids.push(id);
        }
    }
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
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
