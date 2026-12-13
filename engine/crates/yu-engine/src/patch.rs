use std::path::{Path, PathBuf};

use yu_format::text::{CodecConfig, DisplayConfig, TunnelTable};
use yu_format::Codec;
use yu_vfs::LookupKey;

use crate::project::{Project, CODEC};
use crate::{json, Failure};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PatchKind {
    #[default]
    Auto,

    Original,

    Gbk,

    Big5,

    Cp949,

    Cp1252,

    Tunnel,

    Utf8,
}

impl PatchKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            PatchKind::Auto => "auto",
            PatchKind::Original => "original",
            PatchKind::Gbk => "gbk",
            PatchKind::Big5 => "big5",
            PatchKind::Cp949 => "cp949",
            PatchKind::Cp1252 => "cp1252",
            PatchKind::Tunnel => "tunnel",
            PatchKind::Utf8 => "utf8",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(PatchKind::Auto),
            "original" | "off" | "none" | "cp932" | "sjis" | "shift_jis" => Ok(PatchKind::Original),
            "gbk" | "cp936" | "gb2312" => Ok(PatchKind::Gbk),
            "big5" | "cp950" | "big-5" => Ok(PatchKind::Big5),
            "cp949" | "uhc" | "euc-kr" | "euckr" | "kr" | "korean" => Ok(PatchKind::Cp949),
            "cp1252" | "windows-1252" | "win1252" | "es" | "spanish" => Ok(PatchKind::Cp1252),
            "tunnel" | "sjis_ext" => Ok(PatchKind::Tunnel),
            "utf8" | "utf-8" => Ok(PatchKind::Utf8),
            other => Err(format!(
                "unknown patch type `{other}`; available: auto | original | gbk | big5 | cp949 | cp1252 | tunnel | utf8"
            )),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PatchProfile {
    pub kind: PatchKind,

    pub execution: Codec,

    pub text_default: Codec,

    pub name: Codec,

    pub tunnel: Option<TunnelTable>,

    pub font: Option<PatchFont>,

    pub uif: Option<crate::uif::UifProfile>,

    pub source: PatchSource,

    pub evidence: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchSource {
    Cli,

    Manifest,

    Heuristic,

    Default,
}

impl PatchSource {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            PatchSource::Cli => "cli",
            PatchSource::Manifest => "manifest",
            PatchSource::Heuristic => "heuristic",
            PatchSource::Default => "default",
        }
    }
}

impl Default for PatchProfile {
    fn default() -> Self {
        Self {
            kind: PatchKind::Original,
            execution: Codec::Cp932,
            text_default: Codec::Cp932,
            name: Codec::Cp932,
            tunnel: None,
            font: None,
            uif: None,
            source: PatchSource::Default,
            evidence: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchFont {
    pub path: PathBuf,

    pub declared_name: Option<String>,

    pub source: String,

    pub force: bool,
}

impl PatchFont {
    pub const MAX_BYTES: u64 = 64 * 1024 * 1024;

    pub fn load(&self) -> Result<Vec<u8>, Failure> {
        let meta = std::fs::metadata(&self.path).map_err(|e| {
            Failure::runtime(format!(
                "failed to read patch font {}: {e}",
                self.path.display()
            ))
        })?;
        if meta.len() == 0 {
            return Err(Failure::runtime(format!(
                "patch font {} is an empty file",
                self.path.display()
            )));
        }
        if meta.len() > Self::MAX_BYTES {
            return Err(Failure::runtime(format!(
                "patch font {} exceeds {}MiB",
                self.path.display(),
                Self::MAX_BYTES / (1024 * 1024)
            )));
        }
        std::fs::read(&self.path).map_err(|e| {
            Failure::runtime(format!(
                "failed to read patch font {}: {e}",
                self.path.display()
            ))
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PatchSelection {
    pub kind: PatchKind,
}

impl PatchSelection {
    #[must_use]
    pub const fn new(kind: PatchKind) -> Self {
        Self { kind }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        PatchKind::parse(value).map(Self::new)
    }

    pub fn profile(self, project: &Project) -> Result<PatchProfile, Failure> {
        let mut profile = match self.kind {
            PatchKind::Original => PatchProfile {
                kind: PatchKind::Original,
                source: PatchSource::Cli,
                evidence: vec!["cli: original".to_string()],
                ..PatchProfile::default()
            },
            PatchKind::Gbk => PatchProfile {
                kind: PatchKind::Gbk,
                execution: Codec::Gbk,
                text_default: Codec::Gbk,
                name: Codec::Cp932,
                source: PatchSource::Cli,
                evidence: vec!["cli: gbk".to_string()],
                ..PatchProfile::default()
            },
            PatchKind::Big5 => PatchProfile {
                kind: PatchKind::Big5,
                execution: Codec::Big5,
                text_default: Codec::Big5,
                name: Codec::Cp932,
                source: PatchSource::Cli,
                evidence: vec!["cli: big5".to_string()],
                ..PatchProfile::default()
            },
            PatchKind::Cp949 => PatchProfile {
                kind: PatchKind::Cp949,
                execution: Codec::Cp949,
                text_default: Codec::Cp949,
                name: Codec::Cp932,
                source: PatchSource::Cli,
                evidence: vec!["cli: cp949".to_string()],
                ..PatchProfile::default()
            },
            PatchKind::Cp1252 => PatchProfile {
                kind: PatchKind::Cp1252,
                execution: Codec::Cp1252,
                text_default: Codec::Cp1252,
                name: Codec::Cp932,
                source: PatchSource::Cli,
                evidence: vec!["cli: cp1252".to_string()],
                ..PatchProfile::default()
            },
            PatchKind::Utf8 => PatchProfile {
                kind: PatchKind::Utf8,
                execution: Codec::Utf8,
                text_default: Codec::Utf8,
                name: Codec::Cp932,
                source: PatchSource::Cli,
                evidence: vec!["cli: utf8".to_string()],
                ..PatchProfile::default()
            },
            PatchKind::Tunnel => {
                let tunnel = read_tunnel(project, None)?.ok_or_else(|| {
                    Failure::runtime(
                        "patch type tunnel needs the game root's sjis_ext.bin (not found)",
                    )
                })?;
                PatchProfile {
                    kind: PatchKind::Tunnel,
                    execution: Codec::Cp932,
                    text_default: Codec::Cp932,
                    name: Codec::Cp932,
                    tunnel: Some(tunnel),
                    source: PatchSource::Cli,
                    evidence: vec!["cli: tunnel".to_string()],
                    ..PatchProfile::default()
                }
            }
            PatchKind::Auto => return detect(project),
        };
        attach_patch_font(&mut profile, project)?;
        attach_uif(&mut profile, project)?;
        Ok(profile)
    }
}

impl PatchProfile {
    #[must_use]
    pub fn codecs(&self) -> CodecConfig {
        CodecConfig {
            script: self.execution,
            text: self.text_default,
            name: self.name,
        }
    }

    #[must_use]
    pub fn display(&self) -> DisplayConfig {
        let transform = self
            .uif
            .as_ref()
            .map(|uif| &uif.render)
            .filter(|transform| !transform.is_empty())
            .map(|transform| std::sync::Arc::new(transform.clone()));
        DisplayConfig {
            default: self.text_default,
            tunnel: self.tunnel.clone(),
            transform,
        }
    }

    #[must_use]
    pub fn summary(&self) -> String {
        format!(
            "kind={} source={} execution={} text={} name={} tunnel={} font={}",
            self.kind.as_str(),
            self.source.as_str(),
            self.execution.as_str(),
            self.text_default.as_str(),
            self.name.as_str(),
            self.tunnel.as_ref().is_some_and(|t| !t.is_empty()),
            self.font
                .as_ref()
                .map_or_else(|| "-".to_string(), |font| font.path.display().to_string())
        )
    }
}

pub fn detect(project: &Project) -> Result<PatchProfile, Failure> {
    let mut profile = detect_route(project)?;
    attach_patch_font(&mut profile, project)?;
    attach_uif(&mut profile, project)?;
    Ok(profile)
}

fn attach_uif(profile: &mut PatchProfile, project: &Project) -> Result<(), Failure> {
    let Some(uif) = crate::uif::detect(project)? else {
        return Ok(());
    };
    if let Some(font) = uif.font.clone() {
        if let Some(existing) = profile.font.as_ref() {
            log::warn!(
                target: "yu-font",
                "[uif] the hook.ini patch font {} and the UIF font_manager {} both exist; UIF wins",
                existing.path.display(),
                font.path.display()
            );
        }
        profile.font = Some(font);
    }
    if let Some(tunnel) = uif.tunnel.clone() {
        if profile.tunnel.is_none() {
            if profile.execution == Codec::Cp932 {
                profile.tunnel = Some(tunnel);
            } else {
                log::warn!(
                    target: "yu-engine::uif",
                    "[uif] tunnel_mapping exists, but the current runtime codec {} is not CP932; ignoring the tunnel",
                    profile.execution.as_str()
                );
            }
        }
    }
    profile.evidence.extend(uif.evidence.clone());
    log::info!(
        target: "yu-engine::uif",
        "[uif] detected a UniversalInjectorFramework patch: {}",
        uif.summary()
    );
    profile.uif = Some(uif);
    Ok(())
}

fn detect_route(project: &Project) -> Result<PatchProfile, Failure> {
    if let Some(manifest) = read_manifest(project)? {
        return Ok(manifest);
    }

    if let Some(tunnel) = read_tunnel(project, None)? {
        return Ok(PatchProfile {
            kind: PatchKind::Tunnel,
            execution: Codec::Cp932,
            text_default: Codec::Cp932,
            name: Codec::Cp932,
            tunnel: Some(tunnel),
            source: PatchSource::Heuristic,
            evidence: vec!["heuristic: sjis_ext.bin".to_string()],
            ..PatchProfile::default()
        });
    }

    if has_yuris_tools_signature(project) {
        return Ok(PatchProfile {
            kind: PatchKind::Gbk,
            execution: Codec::Gbk,
            text_default: Codec::Gbk,
            name: Codec::Cp932,
            source: PatchSource::Heuristic,
            evidence: vec![
                "heuristic: YURIS_TOOLS signature (MyDll PDB/import);                  prefer explicit --patch gbk for correctness"
                    .to_string(),
            ],
            ..PatchProfile::default()
        });
    }

    if let Some((codec, evidence)) = static_codec_for_v555(project) {
        let mut profile = match codec {
            Codec::Gbk => PatchProfile {
                kind: PatchKind::Gbk,
                execution: Codec::Gbk,
                text_default: Codec::Gbk,
                name: Codec::Cp932,
                source: PatchSource::Heuristic,
                ..PatchProfile::default()
            },
            Codec::Big5 => PatchProfile {
                kind: PatchKind::Big5,
                execution: Codec::Big5,
                text_default: Codec::Big5,
                name: Codec::Cp932,
                source: PatchSource::Heuristic,
                ..PatchProfile::default()
            },
            Codec::Cp949 => PatchProfile {
                kind: PatchKind::Cp949,
                execution: Codec::Cp949,
                text_default: Codec::Cp949,
                name: Codec::Cp932,
                source: PatchSource::Heuristic,
                ..PatchProfile::default()
            },
            Codec::Cp1252 => PatchProfile {
                kind: PatchKind::Cp1252,
                execution: Codec::Cp1252,
                text_default: Codec::Cp1252,
                name: Codec::Cp932,
                source: PatchSource::Heuristic,
                ..PatchProfile::default()
            },
            Codec::Cp932 => PatchProfile {
                source: PatchSource::Heuristic,
                ..PatchProfile::default()
            },
            Codec::Utf8 => PatchProfile {
                kind: PatchKind::Utf8,
                execution: Codec::Utf8,
                text_default: Codec::Utf8,
                name: Codec::Cp932,
                source: PatchSource::Heuristic,
                ..PatchProfile::default()
            },
        };
        profile.evidence.push(evidence);
        return Ok(profile);
    }

    if let Some(evidence) = detect_utf8_by_script_literals(project) {
        return Ok(PatchProfile {
            kind: PatchKind::Utf8,
            execution: Codec::Utf8,
            text_default: Codec::Utf8,
            name: Codec::Cp932,
            source: PatchSource::Heuristic,
            evidence: vec![evidence],
            ..PatchProfile::default()
        });
    }

    Ok(PatchProfile::default())
}

fn is_literal_quote(byte: u8) -> bool {
    matches!(byte, 0x22 | 0x27 | 0x60)
}

fn strip_terminator(content: &[u8]) -> &[u8] {
    for term in [0x22u8, 0x27, 0x60] {
        if let Some(rest) = content.strip_suffix(&[term]) {
            return rest;
        }
    }
    content
}

fn detect_utf8_by_script_literals(project: &Project) -> Option<String> {
    const MAX_SCRIPTS: usize = 512;
    const MAX_TOTAL_BYTES: u64 = 32 * 1024 * 1024;
    const MAX_SCRIPT_BYTES: u64 = 8 * 1024 * 1024;
    const MAX_LITERALS: usize = 8192;
    const PER_SCRIPT_LITERALS: usize = 64;
    const MIN_LITERALS: u32 = 8;
    const MIN_NON_ASCII: u64 = 64;

    let key = project.resolve_script_key(None).ok()?;
    let source = project.open_source().ok()?;
    let dir = LookupKey::new(b"ysbin", CODEC).ok()?;
    let mut names: Vec<(u64, Vec<u8>)> = source
        .list(&dir)
        .ok()?
        .into_iter()
        .filter(|entry| matches!(entry.kind, yu_vfs::EntryKind::File))
        .filter_map(|entry| {
            let size = entry.size?;
            if size > MAX_SCRIPT_BYTES || script_id_of_name(&entry.name).is_none() {
                return None;
            }
            Some((size, entry.name))
        })
        .collect();
    names.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    names.truncate(MAX_SCRIPTS);

    let mut literals = 0u32;
    let mut multibyte_chars = 0u64;
    let mut total_bytes = 0u64;
    'scripts: for (size, name) in names {
        if total_bytes.saturating_add(size) > MAX_TOTAL_BYTES {
            continue;
        }
        let mut raw = b"ysbin/".to_vec();
        raw.extend_from_slice(&name);
        let Ok(path) = LookupKey::new(&raw, CODEC) else {
            continue;
        };
        let Ok(data) = source.open(&path) else {
            continue;
        };
        let Some(script_id) = script_id_of_name(&name) else {
            continue;
        };
        let Ok(script) = yu_rt::tables::ScriptFile::parse(script_id, &data, key.bytes) else {
            continue;
        };
        total_bytes += size;
        let mut script_literals = 0usize;
        'windows: for pc in 0..script.group_count() {
            for rec in script.group_windows(pc) {
                let Some(payload) = script.window_payload(rec) else {
                    continue;
                };
                let mut pos = 0usize;
                while pos + 3 <= payload.len() {
                    let op = payload[pos];
                    let len = u16::from_le_bytes([payload[pos + 1], payload[pos + 2]]) as usize;
                    let Some(end) = pos.checked_add(3 + len) else {
                        break;
                    };
                    if end > payload.len() {
                        break;
                    }
                    if op == 0x4d {
                        let body = &payload[pos + 3..end];

                        let content = body
                            .first()
                            .filter(|b| is_literal_quote(**b))
                            .map_or(body, |_| &body[1..]);
                        let content = strip_terminator(content);
                        if std::str::from_utf8(content).is_err() {
                            return None;
                        }
                        multibyte_chars += content.iter().filter(|b| **b >= 0x80).count() as u64;
                        literals += 1;
                        script_literals += 1;
                        if script_literals >= PER_SCRIPT_LITERALS {
                            break 'windows;
                        }
                    }
                    pos = end;
                }
                if literals >= MAX_LITERALS as u32 {
                    break 'scripts;
                }
            }
        }
    }
    if literals < MIN_LITERALS || multibyte_chars < MIN_NON_ASCII {
        return None;
    }
    Some(format!(
        "heuristic: script literals are valid UTF-8 ({literals} literals,          {multibyte_chars} non-ASCII bytes) -> utf8"
    ))
}

pub(crate) fn is_helper_exe(path: &Path) -> bool {
    let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
        return false;
    };
    matches!(
        stem.to_ascii_lowercase().as_str(),
        "inst"
            | "install"
            | "setup"
            | "uninst"
            | "uninstall"
            | "settings"
            | "setting"
            | "ysicon"
            | "yu-cli"
            | "yu-serve"
            | "yu-engine"
            | "游戏设置"
            | "エンジン設定"
            | "セーブファイル設定"
    )
}

fn static_codec_for_v555(project: &Project) -> Option<(Codec, String)> {
    let version = project.ysc_version()?;
    if !yu_rt::semantics::SemanticProfile::from_yscm_version(version).is_v555() {
        return None;
    }
    let entries = std::fs::read_dir(project.root()).ok()?;
    let mut exes: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        })
        .collect();
    exes.sort_by_key(|path| std::fs::metadata(path).map(|m| m.len()).unwrap_or(0));
    exes.reverse();

    let mut evidence: Vec<(Codec, String)> = Vec::new();
    for exe in exes {
        if is_helper_exe(&exe) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&exe) else {
            continue;
        };
        let Some(codec) = static_codec_in_bytes(&bytes) else {
            continue;
        };
        if evidence.iter().any(|(known, _)| *known == codec) {
            continue;
        }
        let name = exe
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| exe.display().to_string());
        evidence.push((codec, name));
    }
    match evidence.as_slice() {
        [] => None,
        [(codec, name)] => Some((
            *codec,
            format!(
                "heuristic: v555 static lead table in {name} = {}",
                codec.as_str()
            ),
        )),
        _ => {
            let candidates: Vec<Codec> = evidence.iter().map(|(codec, _)| *codec).collect();
            let chosen = probe_codec_by_script_literals(project, &candidates)?;
            let tables = evidence
                .iter()
                .map(|(codec, name)| format!("{name}={}", codec.as_str()))
                .collect::<Vec<_>>()
                .join(", ");
            Some((
                chosen,
                format!(
                    "heuristic: v555 static lead tables conflict ({tables}); \
                     script literal self-check -> {}",
                    chosen.as_str()
                ),
            ))
        }
    }
}

fn probe_codec_by_script_literals(project: &Project, candidates: &[Codec]) -> Option<Codec> {
    const MAX_SCRIPTS: usize = 512;
    const MAX_TOTAL_BYTES: u64 = 32 * 1024 * 1024;
    const MAX_SCRIPT_BYTES: u64 = 8 * 1024 * 1024;
    const MAX_LITERALS: usize = 8192;
    const PER_SCRIPT_LITERALS: usize = 64;
    const MIN_LITERALS: u32 = 8;
    const MIN_NON_ASCII: u64 = 64;

    if candidates.len() < 2 {
        return None;
    }
    let key = project.resolve_script_key(None).ok()?;
    let source = project.open_source().ok()?;
    let dir = LookupKey::new(b"ysbin", CODEC).ok()?;
    let mut names: Vec<(u64, Vec<u8>)> = source
        .list(&dir)
        .ok()?
        .into_iter()
        .filter(|entry| matches!(entry.kind, yu_vfs::EntryKind::File))
        .filter_map(|entry| {
            let size = entry.size?;
            if size > MAX_SCRIPT_BYTES || script_id_of_name(&entry.name).is_none() {
                return None;
            }
            Some((size, entry.name))
        })
        .collect();

    names.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    names.truncate(MAX_SCRIPTS);

    let mut scores = vec![LiteralScore::default(); candidates.len()];
    let mut literals = 0usize;
    let mut total_bytes = 0u64;
    'scripts: for (size, name) in names {
        if total_bytes.saturating_add(size) > MAX_TOTAL_BYTES {
            continue;
        }
        let mut raw = b"ysbin/".to_vec();
        raw.extend_from_slice(&name);
        let Ok(path) = LookupKey::new(&raw, CODEC) else {
            continue;
        };
        let Ok(data) = source.open(&path) else {
            continue;
        };
        let Some(script_id) = script_id_of_name(&name) else {
            continue;
        };
        let Ok(script) = yu_rt::tables::ScriptFile::parse(script_id, &data, key.bytes) else {
            continue;
        };
        total_bytes += size;
        let mut script_literals = 0usize;
        'windows: for pc in 0..script.group_count() {
            for rec in script.group_windows(pc) {
                let Some(payload) = script.window_payload(rec) else {
                    continue;
                };
                let mut pos = 0usize;
                while pos + 3 <= payload.len() {
                    let op = payload[pos];
                    let len = u16::from_le_bytes([payload[pos + 1], payload[pos + 2]]) as usize;
                    let Some(end) = pos.checked_add(3 + len) else {
                        break;
                    };
                    if end > payload.len() {
                        break;
                    }
                    if op == 0x4d {
                        for (index, codec) in candidates.iter().enumerate() {
                            scores[index].score_literal(&payload[pos + 3..end], *codec);
                        }
                        literals += 1;
                        script_literals += 1;
                        if script_literals >= PER_SCRIPT_LITERALS {
                            break 'windows;
                        }
                    }
                    pos = end;
                }
                if literals >= MAX_LITERALS {
                    break 'scripts;
                }
            }
        }
    }

    let mut order: Vec<usize> = (0..candidates.len()).collect();
    order.sort_by_key(|&index| scores[index].score);
    let best = scores[order[0]];
    let second = scores[order[1]];
    if best.closed + best.unterminated < MIN_LITERALS
        || best.non_ascii < MIN_NON_ASCII
        || best.score + 8 > second.score
    {
        return None;
    }
    Some(candidates[order[0]])
}

#[derive(Clone, Copy, Default)]
struct LiteralScore {
    score: u64,
    closed: u32,
    unterminated: u32,
    non_ascii: u64,
}

impl LiteralScore {
    fn score_literal(&mut self, payload: &[u8], codec: Codec) {
        let Some(&term) = payload.first() else {
            return;
        };
        if !matches!(term, b'"' | b'\'' | b'`') {
            return;
        }
        let body = &payload[1..];
        let mut index = 0usize;
        let mut non_ascii = 0u64;
        while index < body.len() {
            let byte = body[index];
            if byte == term {
                self.closed += 1;
                self.non_ascii += non_ascii;
                return;
            }
            if byte == b'\\' {
                index += 2;
                continue;
            }
            if byte >= 0x80 {
                non_ascii += 1;
            }
            if codec.is_lead(byte) {
                if index + 1 < body.len() {
                    index += 2;
                    continue;
                }

                self.score += 12;
                self.unterminated += 1;
                self.non_ascii += non_ascii;
                return;
            }
            index += 1;
        }
        self.score += 8;
        self.unterminated += 1;
        self.non_ascii += non_ascii;
    }
}

fn script_id_of_name(name: &[u8]) -> Option<u32> {
    let digits = name.strip_prefix(b"yst")?.strip_suffix(b".ybn")?;
    if digits.len() != 5 || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(digits).ok()?.parse().ok()
}

fn static_codec_in_bytes(bytes: &[u8]) -> Option<Codec> {
    const SIGNATURE_AT: usize = 0xa0;
    const SIGNATURE_LEN: usize = 0x60;
    if bytes.len() < 256 {
        return None;
    }
    let mut hits = Vec::new();
    for codec in [Codec::Cp932, Codec::Gbk, Codec::Big5] {
        let table = lead_table(codec);
        let signature = &table[SIGNATURE_AT..SIGNATURE_AT + SIGNATURE_LEN];
        let mut found = false;
        for position in memchr::memmem::find_iter(bytes, signature) {
            let Some(start) = position.checked_sub(SIGNATURE_AT) else {
                continue;
            };
            if start + 256 <= bytes.len() && &bytes[start..start + 256] == table {
                found = true;
                break;
            }
        }
        if found {
            hits.push(codec);
        }
    }
    if hits.len() == 1 {
        Some(hits[0])
    } else {
        None
    }
}

fn lead_table(codec: Codec) -> [u8; 256] {
    let mut table = [0u8; 256];
    for (byte, slot) in table.iter_mut().enumerate() {
        let byte = byte as u8;
        *slot = u8::from(match codec {
            Codec::Cp932 => matches!(byte, 0x81..=0x9F | 0xE0..=0xFC),
            Codec::Gbk => matches!(byte, 0x81..=0xfe),
            Codec::Big5 => matches!(byte, 0x81..=0x9F | 0xA1..=0xFE),

            Codec::Cp949 => matches!(byte, 0x81..=0xfe),

            Codec::Cp1252 => false,

            Codec::Utf8 => false,
        });
    }
    table
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct HookFont {
    name: Option<String>,

    file: Option<String>,
}

const HOOK_INI_MAX_BYTES: u64 = 256 * 1024;

fn attach_patch_font(profile: &mut PatchProfile, project: &Project) -> Result<(), Failure> {
    if profile.font.is_some() {
        return Ok(());
    }
    let Some(font) = detect_patch_font(project)? else {
        return Ok(());
    };
    profile.evidence.push(font.source.clone());
    profile.font = Some(font);
    Ok(())
}

pub fn detect_patch_font(project: &Project) -> Result<Option<PatchFont>, Failure> {
    detect_patch_font_in(project.root())
}

pub(crate) fn detect_patch_font_in(root: &Path) -> Result<Option<PatchFont>, Failure> {
    let Some(hook) = find_hook_ini(root) else {
        return Ok(None);
    };
    let meta = std::fs::metadata(&hook).map_err(|e| {
        Failure::runtime(format!(
            "failed to read patch config {}: {e}",
            hook.display()
        ))
    })?;
    if meta.len() > HOOK_INI_MAX_BYTES {
        return Err(Failure::runtime(format!(
            "patch config {} exceeds {}KiB",
            hook.display(),
            HOOK_INI_MAX_BYTES / 1024
        )));
    }
    let bytes = std::fs::read(&hook).map_err(|e| {
        Failure::runtime(format!(
            "failed to read patch config {}: {e}",
            hook.display()
        ))
    })?;
    let parsed = parse_hook_font(&bytes);
    let Some(file) = parsed
        .file
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    else {
        return Ok(None);
    };

    let relative = file.replace('\\', "/");
    let hook_dir = hook.parent().unwrap_or(root);
    let hook_fonts = hook_dir.join("fonts");
    let root_fonts = root.join("fonts");
    let mut candidates: Vec<PathBuf> = Vec::new();
    for base in [hook_dir, hook_fonts.as_path(), root, root_fonts.as_path()] {
        let candidate = base.join(&relative);
        if !candidates.contains(&candidate) {
            candidates.push(candidate);
        }
    }
    let Some(path) = candidates.iter().find(|path| path.is_file()).cloned() else {
        let searched = candidates
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(Failure::runtime(format!(
            "patch {} declares font `{file}` but the file is missing (searched: {searched});\
             put the font next to hook.ini in the game root",
            hook.display()
        )));
    };
    let size = std::fs::metadata(&path)
        .map_err(|e| {
            Failure::runtime(format!("failed to read patch font {}: {e}", path.display()))
        })?
        .len();
    if size == 0 {
        return Err(Failure::runtime(format!(
            "patch font {} is an empty file",
            path.display()
        )));
    }
    if size > PatchFont::MAX_BYTES {
        return Err(Failure::runtime(format!(
            "patch font {} exceeds {}MiB",
            path.display(),
            PatchFont::MAX_BYTES / (1024 * 1024)
        )));
    }
    let source = format!(
        "hook.ini: FONTFILENAME={file}{}",
        parsed
            .name
            .as_deref()
            .map(|name| format!(" FONTNAME={name}"))
            .unwrap_or_default()
    );
    Ok(Some(PatchFont {
        path,
        declared_name: parsed.name,
        source,
        force: true,
    }))
}

fn find_hook_ini(root: &Path) -> Option<PathBuf> {
    for dir in [root.to_path_buf(), root.join("data")] {
        let direct = dir.join("hook.ini");
        if direct.is_file() {
            return Some(direct);
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut hits: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.eq_ignore_ascii_case("hook.ini"))
            })
            .collect();
        hits.sort();
        if let Some(hit) = hits.into_iter().next() {
            return Some(hit);
        }
    }
    None
}

fn parse_hook_font(bytes: &[u8]) -> HookFont {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = String::from_utf8_lossy(bytes);
    let mut out = HookFont::default();
    let mut section = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_ascii_lowercase();
            continue;
        }
        if section != "font" {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value
            .trim()
            .trim_matches(|ch| ch == '"' || ch == '\'')
            .trim();
        if value.is_empty() {
            continue;
        }
        match key.as_str() {
            "fontname" => out.name = Some(value.to_string()),
            "fontfilename" => out.file = Some(value.to_string()),
            _ => {}
        }
    }
    out
}

fn read_manifest(project: &Project) -> Result<Option<PatchProfile>, Failure> {
    let Some(bytes) = read_any(project, b"codecs.json", "codecs.json")? else {
        return Ok(None);
    };
    let text = std::str::from_utf8(&bytes)
        .map_err(|e| Failure::runtime(format!("codecs.json is not UTF-8: {e}")))?;
    let value = json::parse(text)
        .map_err(|e| Failure::runtime(format!("codecs.json parse failed: {e}")))?;
    let object = value
        .as_object()
        .ok_or_else(|| Failure::runtime("the codecs.json top level must be an object"))?;

    let mut profile = PatchProfile {
        kind: PatchKind::Gbk,
        source: PatchSource::Manifest,
        evidence: vec!["manifest: codecs.json".to_string()],
        ..PatchProfile::default()
    };
    if let Some(default) = object.get("default") {
        let cfg = parse_codec_object(default)?;
        profile.execution = cfg.script;
        profile.text_default = cfg.text;
        profile.name = cfg.name;
    }

    if profile.execution == Codec::Cp932
        && profile.text_default == Codec::Cp932
        && profile.name == Codec::Cp932
        && object.get("tunnel").is_none()
    {
        profile.kind = PatchKind::Original;
    } else if object.get("tunnel").is_none() {
        profile.kind = match profile.execution {
            Codec::Gbk => PatchKind::Gbk,
            Codec::Big5 => PatchKind::Big5,
            Codec::Cp949 => PatchKind::Cp949,
            Codec::Cp1252 => PatchKind::Cp1252,
            Codec::Utf8 => PatchKind::Utf8,

            Codec::Cp932 => PatchKind::Gbk,
        };
    }
    if let Some(tunnel) = object.get("tunnel") {
        let obj = tunnel
            .as_object()
            .ok_or_else(|| Failure::runtime("codecs.json `tunnel` must be an object"))?;
        let path = obj
            .get("path")
            .and_then(json::Value::as_str)
            .ok_or_else(|| Failure::runtime("codecs.json tunnel.path is missing"))?;
        let table = read_tunnel(project, Some(path))?
            .ok_or_else(|| Failure::runtime(format!("the tunnel table does not exist: {path}")))?;
        profile.tunnel = Some(table);
        profile.kind = PatchKind::Tunnel;
        profile.execution = Codec::Cp932;
        profile.text_default = Codec::Cp932;
    }
    Ok(Some(profile))
}

fn parse_codec_object(value: &json::Value) -> Result<CodecConfig, Failure> {
    let object = value
        .as_object()
        .ok_or_else(|| Failure::runtime("codec config entries must be objects"))?;
    let mut cfg = CodecConfig::default();
    for (key, value) in object {
        let name = value
            .as_str()
            .ok_or_else(|| Failure::runtime(format!("codec field `{key}` must be a string")))?;
        let codec = Codec::from_name(name.trim())
            .map_err(|d| Failure::runtime(format!("codec field `{key}` is invalid: {d}")))?;
        match key.as_str() {
            "script" => cfg.script = codec,
            "text" => cfg.text = codec,
            "name" => cfg.name = codec,
            _ => {}
        }
    }
    Ok(cfg)
}

fn has_yuris_tools_signature(project: &Project) -> bool {
    let Ok(entries) = std::fs::read_dir(project.root()) else {
        return false;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !matches!(ext.to_ascii_lowercase().as_str(), "dll" | "exe") {
            continue;
        }
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if meta.len() > 16 * 1024 * 1024 {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if bytes
            .windows(b"yuris_tools\\ChangeFont".len())
            .any(|w| w == b"yuris_tools\\ChangeFont")
            || bytes.windows(b"MyDll.pdb".len()).any(|w| w == b"MyDll.pdb")
        {
            return true;
        }
    }
    false
}

pub fn load_tunnel(project: &Project) -> Result<Option<TunnelTable>, Failure> {
    read_tunnel(project, None)
}

fn read_tunnel(project: &Project, path: Option<&str>) -> Result<Option<TunnelTable>, Failure> {
    let path = path.unwrap_or("sjis_ext.bin");
    let Some(bytes) = read_any(project, path.as_bytes(), path)? else {
        return Ok(None);
    };
    if bytes.len() > 1024 * 1024 {
        return Err(Failure::runtime(format!("{path} exceeds 1MiB")));
    }
    let table = TunnelTable::from_bytes(&bytes)
        .map_err(|d| Failure::runtime(format!("failed to parse {path}: {d}")))?;
    Ok((!table.is_empty()).then_some(table))
}

fn read_any(project: &Project, key: &[u8], root_name: &str) -> Result<Option<Vec<u8>>, Failure> {
    let source = project.open_source()?;
    if let Ok(key) = LookupKey::new(key, CODEC) {
        if let Ok(bytes) = source.open(&key) {
            return Ok(Some(bytes));
        }
    }
    let path = project.root().join(root_name);
    if path.is_file() {
        return std::fs::read(&path)
            .map(Some)
            .map_err(|e| Failure::runtime(format!("failed to read {}: {e}", path.display())));
    }
    if let Some(patch_root) = project.patch_root() {
        let fallback = patch_root.join(root_name);
        if fallback.is_file() {
            return std::fs::read(&fallback).map(Some).map_err(|e| {
                Failure::runtime(format!("failed to read {}: {e}", fallback.display()))
            });
        }
    }
    Ok(None)
}

pub fn describe(project: &Project) -> Result<String, Failure> {
    let profile = detect(project)?;
    Ok(format!(
        "{} evidence={:?}",
        profile.summary(),
        profile.evidence
    ))
}

#[cfg(test)]
mod patch_font_tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let base = std::env::var_os("YURIS_TEST_TMP")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp")
            });
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = base.join(format!(
            "yu-patch-font-{tag}-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_hook_ini() -> &'static [u8] {
        b"# \xe4\xb8\x8d\xe9\x9c\x80\xe8\xa6\x81\xe7\x9a\x84\xe9\x83\xa8\xe5\x88\x86\xe5\x8f\xaf\xe4\xbb\xa5\xe7\x9b\xb4\xe6\x8e\xa5\xe5\x88\xa0\xe6\x8e\x89\r\n\
          [GLOBAL]\r\nDEBUG=0\r\n\r\n\
          [FONT]\r\n\
          # \xe5\xad\x97\xe4\xbd\x93\xe5\x90\x8d\r\n\
          FONTNAME=qiandong\r\n\
          FONTFILENAME=qiandong.ttf\r\n\
          CHARSET=128\r\n\r\n\
          [WINDOW]\r\nENABLE=0\r\n"
    }

    #[test]
    fn parses_font_section_case_insensitively() {
        let hook = parse_hook_font(sample_hook_ini());
        assert_eq!(hook.name.as_deref(), Some("qiandong"));
        assert_eq!(hook.file.as_deref(), Some("qiandong.ttf"));
    }

    #[test]
    fn ignores_font_keys_outside_font_section() {
        let ini = b"[GLOBAL]\nFONTFILENAME=wrong.ttf\n[FONT]\nfontfilename=ok.ttf\n";
        let hook = parse_hook_font(ini);
        assert_eq!(hook.file.as_deref(), Some("ok.ttf"));
    }

    #[test]
    fn strips_quotes_around_values() {
        let ini = b"[FONT]\nFONTNAME=\"qiandong\"\nFONTFILENAME='fonts\\\\qiandong.ttf'\n";
        let hook = parse_hook_font(ini);
        assert_eq!(hook.name.as_deref(), Some("qiandong"));
        assert_eq!(hook.file.as_deref(), Some("fonts\\\\qiandong.ttf"));
    }

    #[test]
    fn no_hook_ini_means_no_font() {
        let root = temp_root("none");
        assert_eq!(detect_patch_font_in(&root).unwrap(), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn detects_font_next_to_hook_ini() {
        let root = temp_root("direct");
        std::fs::write(root.join("hook.ini"), sample_hook_ini()).unwrap();
        std::fs::write(root.join("qiandong.ttf"), b"not a real font").unwrap();
        let font = detect_patch_font_in(&root).unwrap().unwrap();
        assert_eq!(font.path, root.join("qiandong.ttf"));
        assert_eq!(font.declared_name.as_deref(), Some("qiandong"));
        assert!(font.source.contains("FONTFILENAME=qiandong.ttf"));
        assert_eq!(font.load().unwrap(), b"not a real font");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn detects_font_in_fonts_subdir_and_case_insensitive_hook_name() {
        let root = temp_root("subdir");
        std::fs::create_dir_all(root.join("fonts")).unwrap();
        std::fs::write(root.join("Hook.ini"), sample_hook_ini()).unwrap();
        std::fs::write(root.join("fonts/qiandong.ttf"), b"font").unwrap();
        let font = detect_patch_font_in(&root).unwrap().unwrap();
        assert_eq!(font.path, root.join("fonts/qiandong.ttf"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn detects_font_in_development_data_layout() {
        let root = temp_root("data-layout");
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::write(root.join("data/hook.ini"), sample_hook_ini()).unwrap();
        std::fs::write(root.join("data/qiandong.ttf"), b"font").unwrap();
        let font = detect_patch_font_in(&root).unwrap().unwrap();
        assert_eq!(font.path, root.join("data/qiandong.ttf"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_declared_font_is_explicit_error() {
        let root = temp_root("missing");
        std::fs::write(root.join("hook.ini"), sample_hook_ini()).unwrap();
        let err = detect_patch_font_in(&root).unwrap_err().to_string();
        assert!(
            err.contains("qiandong.ttf"),
            "the error must mention the declared file name: {err}"
        );
        assert!(
            err.contains("file is missing"),
            "the error must say it was not found: {err}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn empty_font_file_is_explicit_error() {
        let root = temp_root("empty");
        std::fs::write(root.join("hook.ini"), sample_hook_ini()).unwrap();
        std::fs::write(root.join("qiandong.ttf"), b"").unwrap();
        let err = detect_patch_font_in(&root).unwrap_err().to_string();
        assert!(err.contains("empty file"), "{err}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn hook_without_font_section_is_not_a_font_patch() {
        let root = temp_root("nofont");
        std::fs::write(root.join("hook.ini"), b"[GLOBAL]\nDEBUG=0\n").unwrap();
        assert_eq!(detect_patch_font_in(&root).unwrap(), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn static_lead_table_detects_each_codec() {
        for codec in [Codec::Cp932, Codec::Gbk, Codec::Big5] {
            let mut bytes = vec![0xffu8; 37];
            bytes.extend_from_slice(&lead_table(codec));
            bytes.extend_from_slice(&[0xaau8; 19]);
            assert_eq!(
                static_codec_in_bytes(&bytes),
                Some(codec),
                "{} lead table",
                codec.as_str()
            );
        }
    }

    #[test]
    fn static_lead_table_absent_or_ambiguous_is_none() {
        assert_eq!(static_codec_in_bytes(&[0u8; 512]), None);
        let mut both = Vec::new();
        both.extend_from_slice(&lead_table(Codec::Cp932));
        both.extend_from_slice(&lead_table(Codec::Gbk));
        assert_eq!(
            static_codec_in_bytes(&both),
            None,
            "both tables hit; no guessing"
        );
    }
}

#[cfg(test)]
mod static_codec_scan_tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let base = std::env::var_os("YURIS_TEST_TMP")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp")
            });
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = base.join(format!(
            "yu-patch-static-{tag}-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn synthetic_555(tag: &str, exes: &[(&str, Codec, usize)]) -> (Project, PathBuf) {
        let root = temp_root(tag);
        let data = root.join("data");
        std::fs::create_dir_all(data.join("ysbin")).unwrap();
        let mut header = b"YSCM".to_vec();
        header.extend_from_slice(&555u32.to_le_bytes());
        std::fs::write(data.join("ysbin/ysc.ybn"), header).unwrap();
        for (name, codec, padding) in exes {
            let mut bytes = vec![0u8; *padding];
            bytes.extend_from_slice(&lead_table(*codec));
            std::fs::write(root.join(name), bytes).unwrap();
        }
        let project = Project::discover(&root, None).unwrap();
        (project, root)
    }

    #[test]
    fn helper_exe_names_are_classified() {
        for name in [
            "游戏设置.exe",
            "settings.exe",
            "Settings.exe",
            "inst.exe",
            "install.exe",
            "ysicon.exe",
            "エンジン設定.exe",
        ] {
            assert!(
                is_helper_exe(Path::new(name)),
                "{name} should be classified as a helper"
            );
        }
        for name in [
            "MainGame.exe",
            "Sample5.exe",
            "ゲーム本体.exe",
            "sample.exe",
        ] {
            assert!(!is_helper_exe(Path::new(name)), "{name} is not a helper");
        }
    }

    #[test]
    fn helper_exe_encoding_does_not_poison_or_override_main_exe() {
        let (project, root) = synthetic_555(
            "helper",
            &[
                ("MainGame.exe", Codec::Cp932, 1024),
                ("游戏设置.exe", Codec::Gbk, 0),
            ],
        );
        let (codec, evidence) = static_codec_for_v555(&project).expect("the main-exe static table");
        assert_eq!(codec, Codec::Cp932);
        assert!(evidence.contains("MainGame.exe"), "{evidence}");
        assert!(!evidence.contains("游戏设置.exe"), "{evidence}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn main_exe_conflict_is_none() {
        let (project, root) = synthetic_555(
            "conflict",
            &[
                ("main_a.exe", Codec::Cp932, 1024),
                ("main_b.exe", Codec::Gbk, 512),
            ],
        );
        assert_eq!(
            static_codec_for_v555(&project),
            None,
            "main-exe codec conflict; no guessing"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn literal_scores_pick_the_table_that_closes_gbk_text() {
        let pc3 = b"\x22\xd1\xe0\x22";

        let mut gbk = LiteralScore::default();
        gbk.score_literal(pc3, Codec::Gbk);
        assert_eq!((gbk.closed, gbk.unterminated, gbk.score), (1, 0, 0));
        let mut cp932 = LiteralScore::default();
        cp932.score_literal(pc3, Codec::Cp932);
        assert_eq!((cp932.closed, cp932.unterminated), (0, 1));

        let long = b"\x22\xa1\xbe\xb9\xb2\xcd\xa8\xa1\xbf\xcc\xec\xca\xb9\
                     \xb3\xc1\xc3\xdf\xb5\xc4\xd0\xa1\xd5\xf2\xa1\xaa\xc3\xd7\
                     \xb5\xc2\xb1\xb4\xb6\xfb\x22";
        let mut gbk = LiteralScore::default();
        gbk.score_literal(long, Codec::Gbk);
        let mut cp932 = LiteralScore::default();
        cp932.score_literal(long, Codec::Cp932);
        assert_eq!(gbk.score, 0, "GBK should close");
        assert!(cp932.score >= 8, "CP932 should not close: {}", cp932.score);
    }

    #[test]
    fn patch_kind_parses_all_routes_and_aliases() {
        for (value, kind) in [
            ("auto", PatchKind::Auto),
            ("original", PatchKind::Original),
            ("cp932", PatchKind::Original),
            ("gbk", PatchKind::Gbk),
            ("big5", PatchKind::Big5),
            ("cp950", PatchKind::Big5),
            ("cp949", PatchKind::Cp949),
            ("uhc", PatchKind::Cp949),
            ("euc-kr", PatchKind::Cp949),
            ("kr", PatchKind::Cp949),
            ("cp1252", PatchKind::Cp1252),
            ("windows-1252", PatchKind::Cp1252),
            ("es", PatchKind::Cp1252),
            ("spanish", PatchKind::Cp1252),
            ("utf8", PatchKind::Utf8),
            ("utf-8", PatchKind::Utf8),
            ("tunnel", PatchKind::Tunnel),
        ] {
            assert_eq!(PatchKind::parse(value).unwrap(), kind, "{value}");
        }
        assert!(PatchKind::parse("euc-jp").is_err());
    }

    #[test]
    fn script_names_map_to_script_ids() {
        assert_eq!(script_id_of_name(b"yst00273.ybn"), Some(273));
        assert_eq!(script_id_of_name(b"yst00000.ybn"), Some(0));
        assert_eq!(script_id_of_name(b"ysc.ybn"), None);
        assert_eq!(script_id_of_name(b"yst273.ybn"), None);
        assert_eq!(script_id_of_name(b"yst00a73.ybn"), None);
    }
}
