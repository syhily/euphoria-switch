use std::path::PathBuf;

use yu_format::key::DEFAULT_KEY_BYTES;
use yu_vfs::LookupKey;

use crate::Failure;
use crate::keys::KeySource;
use crate::keys::MAX_SAMPLE_BYTES;
use crate::keys::MAX_SAMPLES;
use crate::keys::Sample;
use crate::keys::ScriptKey;
use crate::keys::editor_vote_key;
use crate::keys::has_extension;
use crate::keys::is_script_name;
use crate::keys::resolve_v2_key;
use crate::keys::rx_yuris_key;
use crate::keys::scan_one_exe;
use crate::keys::validate_key;
use crate::project::CODEC;
use crate::project::Project;
impl Project {
    pub fn resolve_script_key(&self, explicit: Option<[u8; 4]>) -> Result<ScriptKey, Failure> {
        if let Some(bytes) = explicit {
            return Ok(ScriptKey {
                bytes,
                source: KeySource::Explicit,
            });
        }

        let (samples, command_count, table) = self.load_key_samples()?;
        if samples.is_empty() {
            return Ok(ScriptKey {
                bytes: DEFAULT_KEY_BYTES,
                source: KeySource::Default,
            });
        }

        let v2 = samples
            .iter()
            .filter(|sample| yu_format::script::ystb::is_v2(sample.version))
            .count();
        if v2 > 0 {
            if v2 != samples.len() {
                return Err(Failure::runtime(format!(
                    "the script samples mix V2/V5 versions ({v2}/{}); one key family cannot decide",
                    samples.len()
                )));
            }
            let Some(table) = table.as_ref() else {
                return Err(Failure::runtime(
                    "V2 key recovery needs the `ysbin/ysc.ybn` command table (RETURNCODE by name);\
                     the table is missing or failed to parse",
                ));
            };
            return resolve_v2_key(&samples, table);
        }

        if let Some(bytes) = rx_yuris_key(&samples).filter(|key| validate_key(*key, &samples, command_count)) {
            return Ok(ScriptKey {
                bytes,
                source: KeySource::RxYurisHeader,
            });
        }
        if let Some(bytes) = editor_vote_key(&samples).filter(|key| validate_key(*key, &samples, command_count)) {
            return Ok(ScriptKey {
                bytes,
                source: KeySource::EditorVote,
            });
        }
        if validate_key(DEFAULT_KEY_BYTES, &samples, command_count) {
            return Ok(ScriptKey {
                bytes: DEFAULT_KEY_BYTES,
                source: KeySource::Default,
            });
        }
        if let Some(key) = self.scan_exe_keys(&samples, command_count) {
            return Ok(key);
        }
        Err(Failure::runtime(
            "cannot resolve the script key: first-window bootstrap, window voting, defaults, and exe scan all failed the structural self-check;\
             key-switched releases can pass --script-key explicitly (8 hex digits)",
        ))
    }

    pub(super) fn load_key_samples(
        &self,
    ) -> Result<
        (
            Vec<Sample>,
            Option<usize>,
            Option<yu_format::script::yscm::CommandTable>,
        ),
        Failure,
    > {
        let source = self.open_source()?;
        let dir = LookupKey::new(b"ysbin", CODEC)
            .map_err(|d| Failure::runtime(format!("failed to build the ysbin key: {d}")))?;
        let entries = source.list(&dir).unwrap_or_default();
        let mut scripts: Vec<(u64, Vec<u8>)> = entries
            .into_iter()
            .filter(|e| is_script_name(&e.name))
            .filter_map(|e| e.size.map(|size| (size, e.name)))
            .filter(|(size, _)| *size <= MAX_SAMPLE_BYTES)
            .collect();

        scripts.sort_by(|a, b| b.0.cmp(&a.0));
        scripts.truncate(MAX_SAMPLES);

        let mut samples = Vec::with_capacity(scripts.len());
        for (_, name) in scripts {
            let mut raw = b"ysbin/".to_vec();
            raw.extend_from_slice(&name);
            let Ok(key) = LookupKey::new(&raw, CODEC) else {
                continue;
            };
            if let Ok(data) = source.open(&key) {
                let version = if data.len() >= 8 && &data[..4] == b"YSTB" {
                    u32::from_le_bytes(data[4..8].try_into().unwrap())
                } else {
                    0
                };
                samples.push(Sample { data, version });
            }
        }

        let ysc_bytes = LookupKey::new(b"ysbin/ysc.ybn", CODEC)
            .ok()
            .and_then(|key| source.open(&key).ok())
            .filter(|data| data.len() >= 12 && &data[..4] == b"YSCM");
        let command_count = ysc_bytes
            .as_ref()
            .map(|data| u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize);
        let table = ysc_bytes
            .as_deref()
            .and_then(|data| yu_format::script::yscm::CommandTable::parse(data, b"ysbin/ysc.ybn").ok());
        Ok((samples, command_count, table))
    }

    pub(super) fn scan_exe_keys(&self, samples: &[Sample], command_count: Option<usize>) -> Option<ScriptKey> {
        let mut exes: Vec<PathBuf> = Vec::new();
        for dir in [self.root(), self.data_root()] {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            let mut found: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_file() && has_extension(p, "exe"))
                .collect();
            found.sort();
            for path in found {
                if !exes.contains(&path) {
                    exes.push(path);
                }
            }
        }
        for exe in exes {
            if let Some(key) = scan_one_exe(&exe, samples, command_count) {
                return Some(key);
            }
        }
        None
    }
}
