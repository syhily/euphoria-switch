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

struct Sample {
    data: Vec<u8>,
   
    version: u32,
}

impl Project {
   
   
   
   
   
    pub fn resolve_script_key(
        &self,
        explicit: Option<[u8; 4]>,
    ) -> Result<ScriptKey, Failure> {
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
            .filter(|sample| yu_format::ystb::is_v2(sample.version))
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
                     表缺失或解析失败",
                ));
            };
            return resolve_v2_key(&samples, table);
        }

        if let Some(bytes) = rx_yuris_key(&samples)
            .filter(|key| validate_key(*key, &samples, command_count))
        {
            return Ok(ScriptKey {
                bytes,
                source: KeySource::RxYurisHeader,
            });
        }
        if let Some(bytes) =
            editor_vote_key(&samples).filter(|key| validate_key(*key, &samples, command_count))
        {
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
             换钥作品可用 --script-key 显式指定(8 hex digits)",
        ))
    }

   
    fn load_key_samples(
        &self,
    ) -> Result<(Vec<Sample>, Option<usize>, Option<yu_format::yscm::CommandTable>), Failure> {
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
            .and_then(|data| yu_format::yscm::CommandTable::parse(data, b"ysbin/ysc.ybn").ok());
        Ok((samples, command_count, table))
    }

   
   
   
   
   
   
    fn scan_exe_keys(
        &self,
        samples: &[Sample],
        command_count: Option<usize>,
    ) -> Option<ScriptKey> {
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

fn resolve_v2_key(
    samples: &[Sample],
    table: &yu_format::yscm::CommandTable,
) -> Result<ScriptKey, Failure> {
    let mut candidates: Vec<([u8; 4], KeySource)> = Vec::new();
    let push = |bytes: [u8; 4], source: KeySource, out: &mut Vec<([u8; 4], KeySource)>| {
        if !out.iter().any(|(key, _)| *key == bytes) {
            out.push((bytes, source));
        }
    };
    push(
        [0u8; 4],
        KeySource::V2Probe { label: "zero" },
        &mut candidates,
    );
    push(DEFAULT_KEY_BYTES, KeySource::Default, &mut candidates);
    push(
        [0x07, 0xB4, 0x02, 0x4A],
        KeySource::V2Probe {
            label: "legacy-07b4024a",
        },
        &mut candidates,
    );
    if let Some(sample) = samples.first() {
        let data = &sample.data;
        if data.len() >= 0x30 {
            push(
                [data[0x2C], data[0x2D], data[0x2E], data[0x2F]],
                KeySource::V2Probe {
                    label: "header-0x2c",
                },
                &mut candidates,
            );
        }
       
        if data.len() >= 0x26 {
            let line_cipher = u32::from_le_bytes([data[0x22], data[0x23], data[0x24], data[0x25]]);
            for line in 1..=3u32 {
                push(
                    (line_cipher ^ line).to_le_bytes(),
                    KeySource::V2Probe {
                        label: "first-line",
                    },
                    &mut candidates,
                );
            }
        }
    }

    let mut passed: Vec<([u8; 4], KeySource)> = Vec::new();
    for (key, source) in &candidates {
        let all_ok = samples.iter().all(|sample| {
            yu_format::ystb::Segments::decrypt_with_table(
                &sample.data,
                key,
                table,
                b"key-probe",
            )
            .is_ok()
        });
        if all_ok {
            passed.push((*key, source.clone()));
        }
    }
    match passed.len() {
        1 => {
            let (bytes, source) = passed.pop().expect("length 1");
            Ok(ScriptKey { bytes, source })
        }
        0 => Err(Failure::runtime(format!(
            "V2 key bootstrap failed: all {} candidates failed the structural walk ({})",
            candidates.len(),
            candidates
                .iter()
                .map(|(key, source)| format!("{}={}", hex4(key), source.describe()))
                .collect::<Vec<_>>()
                .join(", ")
        ))),
        _ => Err(Failure::runtime(format!(
            "V2 key not unique: {} candidates passed the structural walk ({}); refusing to guess",
            passed.len(),
            passed
                .iter()
                .map(|(key, source)| format!("{}={}", hex4(key), source.describe()))
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

fn hex4(bytes: &[u8; 4]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn rx_yuris_key(samples: &[Sample]) -> Option<[u8; 4]> {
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

fn editor_vote_key(samples: &[Sample]) -> Option<[u8; 4]> {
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
            let size = u32::from_le_bytes(data[at + 4..at + 8].try_into().unwrap()) ^
                u32::from_le_bytes(key);
            let offset = u32::from_le_bytes(data[at + 8..at + 12].try_into().unwrap()) ^
                u32::from_le_bytes(key);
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
        inst_index: u32::from_le_bytes(data[0x0C..0x10].try_into().unwrap()) as usize,
        args_index: u32::from_le_bytes(data[0x10..0x14].try_into().unwrap()) as usize,
        args_data: u32::from_le_bytes(data[0x14..0x18].try_into().unwrap()),
    })
}

fn validate_key(key: [u8; 4], samples: &[Sample], command_count: Option<usize>) -> bool {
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

fn scan_one_exe(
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
        if (0x20..=0x7E).contains(&data[i]) {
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

#[cfg(test)]
mod tests {
    use super::*;

   
    #[test]
    fn script_key_parse_hex_accepts_all_documented_forms() {
        let expected = [0xD3, 0x6F, 0xAC, 0x96];
        for value in [
            "D36FAC96",
            "d36fac96",
            "0xD36FAC96",
            "0xd36fac96",
            "D3 6F AC 96",
            "D3_6F_AC_96",
            "0xD3:6F:AC:96",
        ] {
            assert_eq!(ScriptKey::parse_hex(value), Ok(expected), "`{value}`");
        }
    }

    #[test]
    fn script_key_parse_hex_rejects_wrong_forms() {
        for value in ["", "D36FAC9", "D36FAC960", "zzzzzzzz", "0x"] {
            let error = ScriptKey::parse_hex(value).unwrap_err();
            assert!(error.contains("8 hex digits"), "`{value}`: {error}");
        }
    }

   
   
   
   
    fn synthetic_script(key: [u8; 4]) -> Vec<u8> {
        fn xor(bytes: &[u8], key: [u8; 4]) -> Vec<u8> {
            bytes
                .iter()
                .enumerate()
                .map(|(i, b)| b ^ key[i & 3])
                .collect()
        }
        let mut out = Vec::new();
        out.extend_from_slice(b"YSTB");
        out.extend_from_slice(&495u32.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());

        out.extend_from_slice(&4u32.to_le_bytes());

        out.extend_from_slice(&12u32.to_le_bytes());

        out.extend_from_slice(&12u32.to_le_bytes());

        out.extend_from_slice(&4u32.to_le_bytes());

        out.extend_from_slice(&0u32.to_le_bytes());

       
        out.extend_from_slice(&xor(&[96, 1, 0, 0], key));
       
        out.extend_from_slice(&xor(&[0, 0, 0, 0, 12, 0, 0, 0, 0, 0, 0, 0], key));
       
        out.extend_from_slice(&xor(&[0u8; 12], key));
       
        out.extend_from_slice(&xor(&[1, 0, 0, 0], key));
        out
    }

    fn sample(key: [u8; 4]) -> Sample {
        Sample {
            data: synthetic_script(key),
            version: 495,
        }
    }

   
    fn v2_table(version: u32) -> yu_format::yscm::CommandTable {
        use yu_format::yscm::Command;
        let cmd = |name: &str| Command {
            name: name.into(),
            argc: 0,
            args: Vec::new(),
        };
        yu_format::yscm::CommandTable {
            version,
            commands: vec![cmd("RETURNCODE"), cmd("IF"), cmd("GO")],
            messages: Vec::new(),
            key_table: Box::new([0u8; 256]),
        }
    }

   
    fn synthetic_v2(key: [u8; 4], version: u32) -> Vec<u8> {
        let xor = |bytes: &[u8]| {
            bytes
                .iter()
                .enumerate()
                .map(|(i, b)| b ^ key[i & 3])
                .collect::<Vec<u8>>()
        };
        let if_at = 10u32;
        let go_at = if_at + 6 + 36;
        let mut code = Vec::new();
       
        code.extend_from_slice(&[0, 1, 7, 0, 0, 0]);
        code.extend_from_slice(&1u32.to_le_bytes());
       
        code.extend_from_slice(&[1, 3, 8, 0, 0, 0]);
        let window = |id: u16, typ: u8, size: u32| {
            let mut w = [0u8; 12];
            w[0..2].copy_from_slice(&id.to_le_bytes());
            w[2] = typ;
            w[4..8].copy_from_slice(&size.to_le_bytes());
            w
        };
        code.extend_from_slice(&window(0, 1, 4));
        code.extend_from_slice(&window(1, 0, go_at));
        code.extend_from_slice(&window(2, 0, go_at));
       
        code.extend_from_slice(&[2, 0, 9, 0, 0, 0]);
        assert_eq!(code.len() as u32, go_at + 6);
        let expr = [0x42, 1, 0, 1];

        let mut out = Vec::new();
        out.extend_from_slice(b"YSTB");
        out.extend_from_slice(&version.to_le_bytes());
        out.extend_from_slice(&(code.len() as u32).to_le_bytes());
        out.extend_from_slice(&(expr.len() as u32).to_le_bytes());
        out.extend_from_slice(&(0x20 + code.len() as u32).to_le_bytes());
        out.extend_from_slice(&[0u8; 12]);
        out.extend_from_slice(&xor(&code));
        out.extend_from_slice(&xor(&expr));
        out
    }

    #[test]
    fn v2_probe_recovers_legacy_key() {
        let key = [0x07, 0xB4, 0x02, 0x4A];
        let table = v2_table(292);
        let samples = vec![Sample {
            data: synthetic_v2(key, 292),
            version: 292,
        }];
        let found = resolve_v2_key(&samples, &table).expect("V2 bootstrap should hit the old key");
        assert_eq!(found.bytes, key);
        assert!(matches!(found.source, KeySource::V2Probe { .. }));
    }

    #[test]
    fn v2_probe_recovers_default_key() {
        let table = v2_table(292);
        let samples = vec![Sample {
            data: synthetic_v2(DEFAULT_KEY_BYTES, 292),
            version: 292,
        }];
        let found = resolve_v2_key(&samples, &table).expect("V2 bootstrap should hit the default key");
        assert_eq!(found.bytes, DEFAULT_KEY_BYTES);
    }

    #[test]
    fn v2_probe_rejects_unknown_key() {
        let table = v2_table(292);
        let samples = vec![Sample {
            data: synthetic_v2([0x11, 0x22, 0x33, 0x44], 292),
            version: 292,
        }];
        let error = resolve_v2_key(&samples, &table).unwrap_err();
        assert!(
            error.to_string().contains("V2 key bootstrap failed"),
            "{}",
            error
        );
    }

    #[test]
    fn rx_yuris_reads_first_window_offset() {
        let key = [0x43, 0x2F, 0x06, 0xB0];
        let samples = vec![sample(key)];
        assert_eq!(rx_yuris_key(&samples), Some(key));
        assert!(validate_key(key, &samples, Some(119)));
    }

    #[test]
    fn editor_vote_recovers_key() {
        let key = [0x11, 0x22, 0x33, 0x44];
        let samples = vec![sample(key)];
        assert_eq!(editor_vote_key(&samples), Some(key));
    }

    #[test]
    fn wrong_key_fails_self_check() {
        let samples = vec![sample([0x43, 0x2F, 0x06, 0xB0])];
        assert!(!validate_key(DEFAULT_KEY_BYTES, &samples, Some(119)));
    }

    #[test]
    fn exe_scan_finds_crc32_of_string() {
        let text = b"ClockupDl";
        let key = crc32(text).to_be_bytes();
        let samples = vec![sample(key)];

        let dir = std::env::var_os("YURIS_TEST_TMP")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../target/test-tmp")
            });
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(format!(
            "fake-key-{}-{}.exe",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&exe, b"\x00\x01\x02ClockupDl\x00Yu-ris\x00").unwrap();
        let found = scan_one_exe(&exe, &samples, Some(119)).expect("the exe scan should hit");
        assert_eq!(found.bytes, key);
        assert!(matches!(found.source, KeySource::ExeScan { .. }));
        std::fs::remove_file(&exe).ok();
    }
}
