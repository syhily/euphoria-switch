mod project_group;
mod resolve_v2_key;
pub use resolve_v2_key::resolve_v2_key;

use std::collections::HashMap;
use std::path::PathBuf;

use yu_format::key::{crc32, DEFAULT_KEY_BYTES};
use yu_vfs::LookupKey;

use crate::project::{Project, CODEC};
use crate::Failure;

const MAX_SAMPLE_BYTES: u64 = 4 * 1024 * 1024;

const MAX_SAMPLES: usize = 4;

const MAX_WINDOW_SIZE: u32 = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeySource {
    Explicit,

    RxYurisHeader,

    EditorVote,

    Default,

    ExeScan { path: PathBuf, text: String },

    V2Probe { label: &'static str },
}

impl KeySource {
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            KeySource::Explicit => "explicit".to_string(),
            KeySource::RxYurisHeader => "rx-yuris:header".to_string(),
            KeySource::EditorVote => "script-editor:vote".to_string(),
            KeySource::Default => "default".to_string(),
            KeySource::ExeScan { path, text } => format!(
                "exe-scan:{}:{text}",
                path.file_name().unwrap_or_default().to_string_lossy()
            ),
            KeySource::V2Probe { label } => format!("v2-probe:{label}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptKey {
    pub bytes: [u8; 4],
    pub source: KeySource,
}

impl ScriptKey {
    pub fn parse_hex(value: &str) -> Result<[u8; 4], String> {
        let cleaned: String = value
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '_' && *c != ':')
            .collect();
        let hex = cleaned
            .strip_prefix("0x")
            .or_else(|| cleaned.strip_prefix("0X"))
            .unwrap_or(&cleaned);
        if hex.len() != 8 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!(
                "script_key needs 8 hex digits (4 bytes), got `{value}`"
            ));
        }
        let mut key = [0u8; 4];
        for (index, slot) in key.iter_mut().enumerate() {
            *slot = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16)
                .map_err(|_| format!("script_key parse failed: `{value}`"))?;
        }
        Ok(key)
    }

    #[must_use]
    pub fn hex(&self) -> String {
        self.bytes
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

pub struct Sample {
    pub data: Vec<u8>,

    pub version: u32,
}

fn hex4(bytes: &[u8; 4]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn rx_yuris_key(samples: &[Sample]) -> Option<[u8; 4]> {
    for sample in samples {
        let data = &sample.data;
        let Some(header) = header(data) else {
            continue;
        };
        if header.args_data == 0 {
            return Some([0, 0, 0, 0]);
        }
        let at = 0x20 + header.inst_index + 8;
        if at + 4 <= data.len() {
            return Some([data[at], data[at + 1], data[at + 2], data[at + 3]]);
        }
    }
    None
}

pub fn editor_vote_key(samples: &[Sample]) -> Option<[u8; 4]> {
    let mut votes: HashMap<[u8; 4], usize> = HashMap::new();
    for sample in samples {
        let data = &sample.data;
        let Some(header) = header(data) else {
            continue;
        };
        let args_start = 0x20 + header.inst_index;
        if header.args_index == 0
            || header.args_index % 12 != 0
            || args_start + header.args_index > data.len()
        {
            continue;
        }
        let mut at = args_start;
        while at + 12 <= args_start + header.args_index {
            let key = [data[at], data[at + 1], data[at + 2], data[at + 3]];
            let size = u32::from_le_bytes(data[at + 4..at + 8].try_into().unwrap())
                ^ u32::from_le_bytes(key);
            let offset = u32::from_le_bytes(data[at + 8..at + 12].try_into().unwrap())
                ^ u32::from_le_bytes(key);
            if size > 0
                && size <= MAX_WINDOW_SIZE
                && offset <= header.args_data
                && size <= header.args_data - offset
            {
                *votes.entry(key).or_insert(0) += 1;
            }
            at += 12;
        }
    }
    votes
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .map(|(key, _)| key)
}

struct Header {
    inst_index: usize,
    args_index: usize,
    args_data: u32,
}

fn header(data: &[u8]) -> Option<Header> {
    if data.len() < 0x20 || &data[..4] != b"YSTB" {
        return None;
    }
    Some(Header {
        inst_index: u32::from_le_bytes(data[0x0c..0x10].try_into().unwrap()) as usize,
        args_index: u32::from_le_bytes(data[0x10..0x14].try_into().unwrap()) as usize,
        args_data: u32::from_le_bytes(data[0x14..0x18].try_into().unwrap()),
    })
}

pub fn validate_key(key: [u8; 4], samples: &[Sample], command_count: Option<usize>) -> bool {
    if samples.is_empty() {
        return false;
    }
    for sample in samples {
        let data = &sample.data;
        let Some(header) = header(data) else {
            return false;
        };
        let count = u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize;
        let args_index = header.args_index as usize;
        if count == 0 || header.inst_index < count * 4 || data.len() < 0x20 + count * 4 {
            return false;
        }
        let inst = &data[0x20..0x20 + count * 4];
        let mut sum = 0usize;
        for i in 0..count {
            let opcode = inst[i * 4] ^ key[0];
            let argc = inst[i * 4 + 1] ^ key[1];
            if let Some(limit) = command_count {
                if usize::from(opcode) >= limit {
                    return false;
                }
            }
            sum += usize::from(argc);
        }
        if sum * 12 != args_index {
            return false;
        }
    }
    true
}

pub fn scan_one_exe(
    path: &std::path::Path,
    samples: &[Sample],
    command_count: Option<usize>,
) -> Option<ScriptKey> {
    const MAX_EXE_BYTES: usize = 64 * 1024 * 1024;
    const MAX_TEXT: usize = 48;
    const MAX_RUNS: usize = 500_000;

    let raw = std::fs::read(path).ok()?;
    let data = &raw[..raw.len().min(MAX_EXE_BYTES)];
    let runs = ascii_runs(data, MAX_TEXT, MAX_RUNS);
    let mut tried: HashMap<[u8; 4], ()> = HashMap::new();
    for run in &runs {
        for len in (1..=run.len()).rev() {
            let text = &run[..len];
            let key = crc32(text).to_be_bytes();
            if tried.insert(key, ()).is_some() {
                continue;
            }
            if validate_key(key, samples, command_count) {
                return Some(ScriptKey {
                    bytes: key,
                    source: KeySource::ExeScan {
                        path: path.to_path_buf(),
                        text: String::from_utf8_lossy(text).into_owned(),
                    },
                });
            }
        }
    }
    None
}

fn ascii_runs<'a>(data: &'a [u8], max_text: usize, max_runs: usize) -> Vec<&'a [u8]> {
    let mut runs = Vec::new();
    let mut start = 0usize;
    for i in 0..data.len() {
        if (0x20..=0x7e).contains(&data[i]) {
            continue;
        }
        if i > start {
            runs.push(&data[start..(start + max_text).min(i)]);
            if runs.len() >= max_runs {
                return runs;
            }
        }
        start = i + 1;
    }
    if data.len() > start {
        runs.push(&data[start..(start + max_text).min(data.len())]);
    }
    runs
}

fn is_script_name(name: &[u8]) -> bool {
    name.len() == 12
        && name.starts_with(b"yst")
        && name.ends_with(b".ybn")
        && name[3..8].iter().all(u8::is_ascii_digit)
}

fn has_extension(path: &std::path::Path, ext: &str) -> bool {
    path.extension()
        .is_some_and(|value| value.eq_ignore_ascii_case(ext))
}
