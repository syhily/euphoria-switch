use std::path::Path;
use std::path::PathBuf;

use yu_format::Codec;

use crate::Failure;
use crate::patch::PatchProfile;
use crate::patch::literal_probe::probe_codec_by_script_literals;
use crate::project::Project;
pub(super) fn attach_uif(profile: &mut PatchProfile, project: &Project) -> Result<(), Failure> {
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

pub(super) fn is_literal_quote(byte: u8) -> bool {
    matches!(byte, 0x22 | 0x27 | 0x60)
}

pub(super) fn strip_terminator(content: &[u8]) -> &[u8] {
    for term in [0x22u8, 0x27, 0x60] {
        if let Some(rest) = content.strip_suffix(&[term]) {
            return rest;
        }
    }
    content
}

pub fn is_helper_exe(path: &Path) -> bool {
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

pub fn static_codec_for_v555(project: &Project) -> Option<(Codec, String)> {
    let version = project.ysc_version()?;
    if !yu_vm::semantics::SemanticProfile::from_yscm_version(version).is_v555() {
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
            format!("heuristic: v555 static lead table in {name} = {}", codec.as_str()),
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

#[derive(Clone, Copy, Default)]
pub struct LiteralScore {
    pub score: u64,
    pub closed: u32,
    pub unterminated: u32,
    pub(super) non_ascii: u64,
}

impl LiteralScore {
    pub fn score_literal(&mut self, payload: &[u8], codec: Codec) {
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

pub fn script_id_of_name(name: &[u8]) -> Option<u32> {
    let digits = name.strip_prefix(b"yst")?.strip_suffix(b".ybn")?;
    if digits.len() != 5 || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(digits).ok()?.parse().ok()
}

pub fn static_codec_in_bytes(bytes: &[u8]) -> Option<Codec> {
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
    if hits.len() == 1 { Some(hits[0]) } else { None }
}

pub fn lead_table(codec: Codec) -> [u8; 256] {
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
