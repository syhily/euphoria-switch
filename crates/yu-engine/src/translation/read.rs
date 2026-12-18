use super::*;

pub(super) fn read_characters(
    document: &Value,
    schema: &str,
    pending: &mut Vec<Pending>,
    report: &mut TranslationReport,
    true_names: bool,
) -> Result<(), Failure> {
    let Some(items) = document.get("characters").and_then(Value::as_array) else {
        return Ok(());
    };
    let match_field = if schema == "yuris-translate-2" {
        "match_translation"
    } else {
        "display_translation"
    };
    for item in items {
        let key = item
            .get("key")
            .and_then(Value::as_str)
            .unwrap_or("<character>");
        let Some(script_id) = item.get("script_id").and_then(Value::as_u64) else {
            report.warnings.push(format!(
                "character {key}: missing script_id (legacy export); character-name replacement skipped"
            ));
            continue;
        };
        let Some(pc) = item.get("pc").and_then(Value::as_u64) else {
            report.warnings.push(format!(
                "character {key}: missing pc (legacy export); character-name replacement skipped"
            ));
            continue;
        };
        let display_raw = item.get(match_field).and_then(Value::as_str).unwrap_or("");
        let name_raw = item
            .get("name_translation")
            .and_then(Value::as_str)
            .unwrap_or("");
        let display_empty = display_raw.trim().is_empty();
        let name_empty = name_raw.trim().is_empty();
        if display_empty && name_empty {
            continue;
        }

        let (left, true_name) = split_name_segments(display_raw);
        let shown = if true_names && !true_name.trim().is_empty() {
            true_name.trim().to_string()
        } else if !name_empty {
            name_raw.to_string()
        } else {
            left.trim().to_string()
        };
        let script_id = u32::try_from(script_id).map_err(|_| {
            Failure::runtime(format!("character {key}: script_id out of u32 range"))
        })?;
        let pc = u32::try_from(pc)
            .map_err(|_| Failure::runtime(format!("character {key}: pc out of u32 range")))?;
        if !display_empty {
            pending.push(Pending {
                origin: format!("character {key} match"),
                target: PendingTarget::Call {
                    script_id,
                    pc,
                    arg: 0,
                },
                text: display_raw.to_string(),
                codec: entry_codec(item),
            });
        }
        if !shown.is_empty() {
            pending.push(Pending {
                origin: format!("character {key} name"),
                target: PendingTarget::Call {
                    script_id,
                    pc,
                    arg: 1,
                },
                text: shown,
                codec: entry_codec(item),
            });
        }
        report.characters += 1;
    }
    Ok(())
}

pub(super) fn read_choices(
    document: &Value,
    pending: &mut Vec<Pending>,
    report: &mut TranslationReport,
) -> Result<(), Failure> {
    let Some(items) = document.get("choices").and_then(Value::as_array) else {
        return Ok(());
    };
    let mut filled = 0usize;
    for item in items {
        let key = item
            .get("key")
            .and_then(Value::as_str)
            .unwrap_or("<choice>");
        let translation = item
            .get("translation")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if translation.is_empty() {
            continue;
        }
        let script_id = item
            .get("script_id")
            .and_then(Value::as_u64)
            .ok_or_else(|| Failure::runtime(format!("choice {key}: missing script_id")))?;
        let pc = item
            .get("pc")
            .and_then(Value::as_u64)
            .ok_or_else(|| Failure::runtime(format!("choice {key}: missing pc")))?;
        let arg = item
            .get("arg")
            .and_then(Value::as_u64)
            .ok_or_else(|| Failure::runtime(format!("choice {key}: missing arg")))?;
        pending.push(Pending {
            origin: format!("choice {key}"),
            target: PendingTarget::Call {
                script_id: u32::try_from(script_id).map_err(|_| {
                    Failure::runtime(format!("choice {key}: script_id out of u32 range"))
                })?,
                pc: u32::try_from(pc)
                    .map_err(|_| Failure::runtime(format!("choice {key}: pc out of u32 range")))?,
                arg: u32::try_from(arg)
                    .map_err(|_| Failure::runtime(format!("choice {key}: arg out of u32 range")))?,
            },
            text: translation,
            codec: entry_codec(item),
        });
        filled += 1;
    }
    report.choices += filled;
    Ok(())
}

pub(super) fn read_literals(document: &Value, pending: &mut Vec<Pending>) -> Result<(), Failure> {
    let Some(items) = document.get("literals").and_then(Value::as_array) else {
        return Ok(());
    };
    for item in items {
        let key = item
            .get("key")
            .and_then(Value::as_str)
            .unwrap_or("<literal>");
        let translation = item
            .get("translation")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if translation.is_empty() {
            continue;
        }
        let number = |field: &str| -> Result<u64, Failure> {
            item.get(field)
                .and_then(Value::as_u64)
                .ok_or_else(|| Failure::runtime(format!("literal {key}: missing {field}")))
        };
        let script_id = u32::try_from(number("script_id")?)
            .map_err(|_| Failure::runtime(format!("literal {key}: script_id out of u32 range")))?;
        let pc = u32::try_from(number("pc")?)
            .map_err(|_| Failure::runtime(format!("literal {key}: pc out of u32 range")))?;
        let window = u16::try_from(number("window")?)
            .map_err(|_| Failure::runtime(format!("literal {key}: window out of u16 range")))?;
        let segment = u32::try_from(number("segment")?)
            .map_err(|_| Failure::runtime(format!("literal {key}: segment out of u32 range")))?;
        pending.push(Pending {
            origin: key.to_string(),
            target: PendingTarget::Literal {
                script_id,
                pc,
                window,
                segment,
            },
            text: translation,
            codec: entry_codec(item),
        });
    }
    Ok(())
}

pub(super) fn read_text(
    document: &Value,
    pending: &mut Vec<Pending>,
    report: &mut TranslationReport,
) -> Result<(), Failure> {
    let Some(items) = document.get("text").and_then(Value::as_array) else {
        return Ok(());
    };
    for item in items {
        let key = item.get("key").and_then(Value::as_str).unwrap_or("<text>");
        let translation = item
            .get("translation")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if translation.is_empty() {
            continue;
        }
        match item.get("source").and_then(Value::as_str).unwrap_or("") {
            "word" => {
                let script_id = item
                    .get("script_id")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| Failure::runtime(format!("word {key}: missing script_id")))?;
                let pc = item
                    .get("pc")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| Failure::runtime(format!("word {key}: missing pc")))?;
                pending.push(Pending {
                    origin: key.to_string(),
                    target: PendingTarget::Word {
                        script_id: u32::try_from(script_id).map_err(|_| {
                            Failure::runtime(format!("word {key}: script_id out of u32 range"))
                        })?,
                        pc: u32::try_from(pc).map_err(|_| {
                            Failure::runtime(format!("word {key}: pc out of u32 range"))
                        })?,
                    },
                    text: translation,
                    codec: entry_codec(item),
                });
            }
            "scenario" => {
                let file = item
                    .get("file")
                    .and_then(Value::as_str)
                    .ok_or_else(|| Failure::runtime(format!("scenario {key}: missing file")))?
                    .to_string();
                let line = item
                    .get("line")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| Failure::runtime(format!("scenario {key}: missing line")))?;
                let seq = item
                    .get("seq")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| Failure::runtime(format!("scenario {key}: missing seq")))?;
                let kind = match item.get("kind").and_then(Value::as_str) {
                    Some("macro") => UnitKind::Macro,
                    Some("text") | None => UnitKind::Text,
                    Some(other) => {
                        report.warnings.push(format!(
                            "scenario {key}: unknown kind `{other}`, treating as text"
                        ));
                        UnitKind::Text
                    }
                };
                let macro_name = item
                    .get("macro")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_ascii_uppercase()
                    .into_bytes();
                pending.push(Pending {
                    origin: key.to_string(),
                    target: PendingTarget::Scenario {
                        file,
                        line: u32::try_from(line).map_err(|_| {
                            Failure::runtime(format!("scenario {key}: line out of u32 range"))
                        })?,
                        seq: u32::try_from(seq).map_err(|_| {
                            Failure::runtime(format!("scenario {key}: seq out of u32 range"))
                        })?,
                        kind,
                        macro_name,
                    },
                    text: translation,
                    codec: entry_codec(item),
                });
            }
            other => report
                .warnings
                .push(format!("text {key}: unknown source `{other}`, skipped")),
        }
    }
    Ok(())
}
