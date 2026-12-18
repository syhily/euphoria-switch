use super::*;
pub fn detect(project: &Project) -> Result<PatchProfile, Failure> {
    let mut profile = detect_route(project)?;
    attach_patch_font(&mut profile, project)?;
    attach_uif(&mut profile, project)?;
    Ok(profile)
}

pub(crate) fn detect_route(project: &Project) -> Result<PatchProfile, Failure> {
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

pub(crate) fn detect_utf8_by_script_literals(project: &Project) -> Option<String> {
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

pub fn detect_patch_font(project: &Project) -> Result<Option<PatchFont>, Failure> {
    detect_patch_font_in(project.root())
}

pub fn detect_patch_font_in(root: &Path) -> Result<Option<PatchFont>, Failure> {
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
