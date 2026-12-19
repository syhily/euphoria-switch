use super::*;

pub(super) fn evaluate_audits(result: &mut ScenarioResult) {
    let floods: Vec<(&'static str, u32, u32, u32, u32, usize, usize)> = result
        .audits
        .iter()
        .map(|audit| {
            (
                audit.name,
                audit.layers,
                audit.ops,
                audit.active,
                audit.visible,
                audit.image_log,
                audit.copy_log,
            )
        })
        .collect();
    for (name, layers, ops, active, _visible, image_log, copy_log) in floods {
        if layers > 3_000 {
            result.find(
                Level::Critical,
                name,
                "state-layer-flood",
                format!("steady state {layers} layers (active {active})"),
            );
        } else if layers > 1_500 {
            result.find(
                Level::Warn,
                name,
                "state-layer-heavy",
                format!("steady state {layers} layers (active {active})"),
            );
        }
        if ops > 3_000 {
            result.find(
                Level::Critical,
                name,
                "state-op-flood",
                format!("steady state {ops} draw ops"),
            );
        } else if ops > 1_000 {
            result.find(
                Level::Warn,
                name,
                "state-op-heavy",
                format!("steady state {ops} draw ops"),
            );
        }
        if image_log > 4_096 {
            result.find(
                Level::Warn,
                name,
                "state-image-log",
                format!("image_log resident entries: {image_log}"),
            );
        }
        if copy_log > 2_048 {
            result.find(
                Level::Warn,
                name,
                "state-copy-log",
                format!("copy_log resident entries: {copy_log}"),
            );
        }
    }

    let mut groups: BTreeMap<&'static str, Vec<usize>> = BTreeMap::new();
    for (index, audit) in result.audits.iter().enumerate() {
        if let Some(anchor) = audit.anchor {
            groups.entry(anchor).or_default().push(index);
        }
    }
    for indices in groups.values() {
        if indices.len() < 2 {
            continue;
        }
        let first_index = *indices.first().unwrap();
        let last_index = *indices.last().unwrap();
        compare_audits(result, first_index, last_index);
    }

    let fatal: Vec<(String, u64, String)> = result
        .diags
        .iter()
        .filter(|(_, diag)| diag.severity == "Fatal")
        .map(|(key, diag)| {
            (
                key.clone(),
                diag.count,
                diag.sample.chars().take(160).collect::<String>(),
            )
        })
        .collect();
    for (key, count, sample) in fatal {
        result.find(
            Level::Critical,
            "diag",
            "fatal-diag",
            format!("{key} ×{count}: {sample}"),
        );
    }
}
