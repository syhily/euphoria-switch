use super::*;
pub(crate) fn parse_profile(
    path: &Path,
    root: &Path,
    value: &Value,
) -> Result<Option<UifProfile>, Failure> {
    let object = value.as_object().ok_or_else(|| {
        Failure::runtime("the UIF config top level must be an object (detection signature)")
    })?;
    if !UIF_KEYS.iter().any(|key| object.contains_key(*key)) {
        log::debug!(
            target: "yu-engine::uif",
            "[uif] {} has no UIF top-level keys; ignoring as plain JSON",
            path.display()
        );
        return Ok(None);
    }
    if object
        .get("injector")
        .and_then(|v| v.get("enable"))
        .and_then(Value::as_bool)
        == Some(false)
    {
        log::info!(
            target: "yu-engine::uif",
            "[uif] injector.enable=false; skipping UIF adaptation"
        );
        return Ok(None);
    }

    let mut evidence = vec![format!("uif: {}", path.display())];
    let mut render = TextTransform::default();
    let mut ui = TextTransform::default();

    let text_processor = object.get("text_processor").filter(|s| enabled(s));
    let custom_sets = text_processor
        .map(|tp| parse_custom_api_sets(tp, &mut evidence))
        .unwrap_or_default();
    let enabled_apis = text_processor
        .and_then(|tp| tp.get("enabled_apis"))
        .map(|v| parse_api_mask(Some(v), &custom_sets, &mut evidence))
        .unwrap_or(ApiMask::All);

    if let Some(section) = object.get("character_substitution") {
        if enabled(section) {
            if let Some(map) = char_map_lenient(
                section.get("source_characters").and_then(Value::as_str),
                section.get("target_characters").and_then(Value::as_str),
                "character_substitution",
            ) {
                evidence.push(format!("uif: character_substitution {} pairs", map.len()));
                render.rules.push(TextRule::ReplaceChars(map));
            }
        }
    }

    let mut conversion_codepage = 932u32;
    let mut use_tunnel = false;
    let mut tunnel_mapping: Option<String> = None;
    if let Some(section) = text_processor {
        conversion_codepage = section
            .get("conversion_codepage")
            .and_then(Value::as_u64)
            .unwrap_or(932) as u32;
        if conversion_codepage != 932 {
            log::warn!(
                target: "yu-engine::uif",
                "[uif] text_processor.conversion_codepage={conversion_codepage}; the kernel auto-detects decoding via the current --switch/assets/,\
                 ensure the encoding path matches this code page (e.g. use --patch gbk for 936)"
            );
            evidence.push(format!("uif: conversion_codepage={conversion_codepage}"));
        }
        use_tunnel = section.get("use_tunnel_decoder").and_then(Value::as_bool) == Some(true);
        if use_tunnel && conversion_codepage != 932 {
            log::warn!(
                target: "yu-engine::uif",
                "[uif] text_processor.use_tunnel_decoder needs conversion_codepage=932; current {conversion_codepage}; disabled per UIF behavior"
            );
            use_tunnel = false;
        }
        tunnel_mapping = section
            .get("tunnel_mapping")
            .and_then(Value::as_str)
            .filter(|m| !m.is_empty())
            .map(str::to_string);

        let mut rules = 0usize;
        let mut render_rules = 0usize;
        let mut ui_rules = 0usize;
        if let Some(items) = section.get("rules").and_then(Value::as_array) {
            for rule in items {
                rules += 1;
                let Some(kind) = rule.get("type").and_then(Value::as_str) else {
                    log::warn!(target: "yu-engine::uif", "[uif] a text_processor rule is missing type; skipped");
                    continue;
                };
                let rule_mask = parse_api_mask(rule.get("apis"), &custom_sets, &mut evidence);
                let render_hit = mask_applies(&rule_mask, &enabled_apis, Sink::Render);
                let ui_hit = mask_applies(&rule_mask, &enabled_apis, Sink::Ui);
                match kind {
                    "replace_chars" => {
                        let Some(map) = char_map_lenient(
                            rule.get("source_chars").and_then(Value::as_str),
                            rule.get("target_chars").and_then(Value::as_str),
                            "text_processor.replace_chars",
                        ) else {
                            continue;
                        };
                        if render_hit {
                            render.rules.push(TextRule::ReplaceChars(map.clone()));
                            render_rules += 1;
                        }
                        if ui_hit {
                            ui.rules.push(TextRule::ReplaceChars(map));
                            ui_rules += 1;
                        }
                    }
                    "replace_full_string" | "replace_substring" => {
                        let pairs = parse_pairs(rule, kind)?;
                        if pairs.is_empty() {
                            continue;
                        }
                        let text_rule = if kind == "replace_full_string" {
                            TextRule::ReplaceFull(pairs)
                        } else {
                            TextRule::ReplaceSubstring(pairs)
                        };
                        if render_hit {
                            render.rules.push(text_rule.clone());
                            render_rules += 1;
                        }
                        if ui_hit {
                            ui.rules.push(text_rule);
                            ui_rules += 1;
                        }
                    }
                    "overwrite" => {
                        let value = rule
                            .get("value")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        let text_rule = TextRule::Overwrite(value);
                        if render_hit {
                            render.rules.push(text_rule.clone());
                            render_rules += 1;
                        }
                        if ui_hit {
                            ui.rules.push(text_rule);
                            ui_rules += 1;
                        }
                    }
                    "replace_regex" => {
                        log::warn!(
                            target: "yu-engine::uif",
                            "[uif] text_processor.replace_regex needs a regex engine, not implemented yet; rule skipped"
                        );
                        evidence.push("uif: replace_regex unsupported".to_string());
                    }
                    other => {
                        log::warn!(
                            target: "yu-engine::uif",
                            "[uif] unknown text_processor rule type `{other}`; skipped"
                        );
                    }
                }
            }
        }
        evidence.push(format!(
            "uif: text_processor rules={rules} render={render_rules} ui={ui_rules}"
        ));
    }

    let tunnel = if use_tunnel {
        tunnel_mapping
            .as_deref()
            .map(tunnel_from_mapping)
            .transpose()?
    } else {
        let section = object.get("tunnel_decoder").filter(|s| enabled(s));
        let table = section
            .and_then(|s| s.get("mapping"))
            .and_then(Value::as_str)
            .filter(|m| !m.is_empty())
            .map(tunnel_from_mapping)
            .transpose()?;
        if let Some(table) = table.as_ref() {
            evidence.push(format!("uif: tunnel_decoder {} chars", table.len()));
        }
        table
    };
    if use_tunnel {
        if let Some(table) = tunnel.as_ref() {
            evidence.push(format!("uif: text_processor tunnel {} chars", table.len()));
        }
    }

    let font = parse_font_manager(root, object.get("font_manager"), &mut evidence)?;

    let window_title = object
        .get("window_manager")
        .filter(|section| enabled(section))
        .and_then(|section| section.get("overwrite_title"))
        .and_then(Value::as_str)
        .filter(|title| !title.is_empty())
        .map(str::to_string);
    if let Some(title) = window_title.as_deref() {
        evidence.push(format!("uif: window_manager title={title}"));
    }

    warn_unsupported_features(object, &mut evidence);

    Ok(Some(UifProfile {
        render,
        ui,
        font,
        window_title,
        tunnel,
        conversion_codepage,
        evidence,
    }))
}

pub(crate) fn parse_font_manager(
    root: &Path,
    section: Option<&Value>,
    evidence: &mut Vec<String>,
) -> Result<Option<PatchFont>, Failure> {
    let Some(section) = section.filter(|s| enabled(s)) else {
        return Ok(None);
    };
    let spoof_creation = section.get("spoof_creation").filter(|s| enabled(s));
    let override_face = spoof_creation
        .and_then(|s| s.get("override_face"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let override_charset = spoof_creation
        .and_then(|s| s.get("override_charset"))
        .and_then(Value::as_u64);
    let spoof_enumeration = section.get("spoof_enumeration").filter(|s| enabled(s));
    if spoof_enumeration.is_some() {
        evidence.push("uif: font_manager spoof_enumeration (ignored by renderer)".to_string());
    }
    if let Some(charset) = override_charset {
        evidence.push(format!(
            "uif: font_manager override_charset={charset} (ignored)"
        ));
    }

    let files = section
        .get("resource_files")
        .map(parse_string_list)
        .transpose()?
        .unwrap_or_default();
    if files.is_empty() {
        if override_face.is_some() {
            log::warn!(
                target: "yu-engine::uif",
                "[uif] font_manager has override_face but no resource_files; cannot inject the font"
            );
        }
        return Ok(None);
    }
    let mut existing = Vec::new();
    for rel in &files {
        let path = resolve_relative(root, rel);
        if path.is_file() {
            existing.push(path);
        } else {
            log::warn!(
                target: "yu-engine::uif",
                "[uif] a font_manager resource font does not exist: {}",
                path.display()
            );
        }
    }
    if existing.is_empty() {
        return Ok(None);
    }
    if existing.len() > 1 {
        log::warn!(
            target: "yu-engine::uif",
            "[uif] font_manager has {} resource fonts; the kernel currently takes over one (preferring the override_face match)",
            existing.len()
        );
    }

    let force = spoof_creation.is_some() && override_face.is_some();
    let chosen = if force {
        match pick_font_for_face(&existing, override_face.as_deref()) {
            Some(index) => index,
            None => {
                log::warn!(
                    target: "yu-engine::uif",
                    "[uif] the resource font's family does not match override_face `{}`; taking the first font",
                    override_face.as_deref().unwrap_or("")
                );
                0
            }
        }
    } else {
        0
    };
    let path = existing[chosen].clone();
    let size = std::fs::metadata(&path)
        .map_err(|e| Failure::runtime(format!("failed to read {}: {e}", path.display())))?
        .len();
    if size == 0 {
        return Err(Failure::runtime(format!(
            "UIF font {} is an empty file",
            path.display()
        )));
    }
    if size > PatchFont::MAX_BYTES {
        return Err(Failure::runtime(format!(
            "UIF font {} exceeds {}MiB",
            path.display(),
            PatchFont::MAX_BYTES / (1024 * 1024)
        )));
    }
    evidence.push(format!(
        "uif: font_manager {} face={} force={}",
        path.display(),
        override_face.as_deref().unwrap_or("-"),
        force
    ));
    Ok(Some(PatchFont {
        path,
        declared_name: override_face,
        source: "uif:font_manager".to_string(),
        force,
    }))
}

pub fn parse_api_mask(
    value: Option<&Value>,
    custom_sets: &BTreeMap<String, BTreeSet<String>>,
    evidence: &mut Vec<String>,
) -> ApiMask {
    let Some(value) = value else {
        return ApiMask::All;
    };
    if value.is_null() {
        return ApiMask::All;
    }
    let mut set = BTreeSet::new();
    let mut all = false;
    collect_mask(value, custom_sets, &mut set, &mut all, evidence);
    if all {
        ApiMask::All
    } else {
        ApiMask::Set(set)
    }
}

pub fn parse_custom_api_sets(
    text_processor: &Value,
    evidence: &mut Vec<String>,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut custom = BTreeMap::new();
    let Some(object) = text_processor.get("api_sets").and_then(Value::as_object) else {
        return custom;
    };
    for (name, value) in object {
        let mask = parse_api_mask(Some(value), &custom, evidence);
        let members = match mask {
            ApiMask::All => all_api_names(),
            ApiMask::Set(set) => set,
        };
        custom.insert(name.to_ascii_lowercase(), members);
    }
    if !custom.is_empty() {
        evidence.push(format!("uif: custom api_sets={}", custom.len()));
    }
    custom
}

pub(crate) fn parse_string_list(value: &Value) -> Result<Vec<String>, Failure> {
    match value {
        Value::String(text) => Ok(vec![text.clone()]),
        Value::Array(items) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| Failure::runtime("a non-string appeared in a uif rule array"))
            })
            .collect(),
        _ => Err(Failure::runtime(
            "uif rule fields must be a string or a string array",
        )),
    }
}

pub(crate) fn parse_pairs(rule: &Value, context: &str) -> Result<Vec<(String, String)>, Failure> {
    let matches = rule
        .get("match")
        .map(parse_string_list)
        .transpose()?
        .unwrap_or_default();
    let replacements = rule
        .get("replacement")
        .map(parse_string_list)
        .transpose()?
        .unwrap_or_default();
    if matches.len() != replacements.len() {
        log::warn!(
            target: "yu-engine::uif",
            "[uif] {context}: {} match entries, {} replacement entries; the shorter length wins per UIF behavior",
            matches.len(),
            replacements.len()
        );
    }
    let count = matches.len().min(replacements.len());
    Ok(matches.into_iter().zip(replacements).take(count).collect())
}

pub fn parse_bson(raw: &[u8]) -> Result<Value, String> {
    let mut bytes = raw.to_vec();
    for byte in &mut bytes {
        *byte ^= 0xff;
    }
    let (value, used) = bson_document(&bytes, 0)?;
    if used != bytes.len() {
        return Err(format!(
            "{} extra bytes after the BSON",
            bytes.len().saturating_sub(used)
        ));
    }
    Ok(value)
}
