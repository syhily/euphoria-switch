use std::path::Path;

use crate::Failure;
use crate::export::ExportReport;
use crate::export::scenarios::decode_text;
use crate::export::translate::write_csv;
use crate::project::Project;
#[allow(clippy::too_many_arguments)]
pub(crate) fn export_runtime_characters(
    project: &Project,
    key: &[u8; 4],
    codec: yu_format::Codec,
    tunnel: Option<&yu_format::text::TunnelTable>,
    static_rows: &[[String; 8]],
    ticks: u32,
    out: &Path,
    report: &mut ExportReport,
) -> Result<(), Failure> {
    use yu_vm::BootConfig;
    use yu_vm::Vm;
    use yu_vm::input::InputTimeline;
    use yu_vm::value::Value;

    let names: std::collections::BTreeSet<&str> = static_rows
        .iter()
        .flat_map(|row| [row[3].as_str(), row[4].as_str()])
        .filter(|name| !name.is_empty())
        .collect();
    if names.is_empty() {
        report
            .warnings
            .push("runtime-characters: the static character table is empty; skipping runtime matching".into());
        return Ok(());
    }

    let source = project.open_source()?;
    let aux = project.open_aux()?;
    let mut vm = Vm::boot_with_aux(
        source,
        Some(aux),
        BootConfig {
            entry_label: "SYSTEM_START".into(),
            script_key: *key,
            codecs: yu_vm::CodecConfig {
                script: codec,
                text: codec,
                name: yu_format::Codec::Cp932,
            },
            ..BootConfig::default()
        },
    )
    .map_err(|e| Failure::runtime(format!("boot failed: {e}")))?;
    for frame in 0..ticks.max(1) {
        let _ = vm.tick_at(frame, &InputTimeline::new());
    }

    let mut rows: Vec<[String; 4]> = Vec::new();
    let mut slots = 0u32;
    for (var, slot) in vm.store().iter() {
        let slot_values = slot.to_values();
        let mut values = Vec::with_capacity(slot_values.len());
        for value in &slot_values {
            let Value::Str(bytes) = value else {
                values.push(String::new());
                continue;
            };
            values.push(decode_text(codec, tunnel, bytes).0);
        }
        let matched: Vec<(usize, &String)> = values
            .iter()
            .enumerate()
            .filter(|(_, text)| !text.is_empty() && names.contains(text.as_str()))
            .collect();
        if matched.len() < 2 {
            continue;
        }
        slots += 1;
        for (index, text) in matched {
            rows.push([var.id.to_string(), index.to_string(), text.clone(), var.display()]);
        }
    }
    if rows.is_empty() {
        report.warnings.push(format!(
        "runtime-characters: no matching array after {ticks} boot ticks (the defining script may not run, or names are assembled dynamically)"
    ));
        return Ok(());
    }
    write_csv(
        &out.join("characters_runtime.csv"),
        &["slot", "index", "value", "var"],
        &rows,
    )?;
    report.runtime_character_slots = slots;
    report.runtime_character_values = rows.len() as u64;
    Ok(())
}
