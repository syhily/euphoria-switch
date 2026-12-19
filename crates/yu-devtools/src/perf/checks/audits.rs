use std::collections::BTreeMap;

use crate::perf::result::Audit;
use crate::perf::result::Level;
use crate::perf::result::ScenarioResult;

pub(crate) fn evaluate_audits(result: &mut ScenarioResult) {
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

fn compare_audits(result: &mut ScenarioResult, first_index: usize, last_index: usize) {
    struct Snap {
        name: &'static str,
        layers: u32,
        ops: u32,
        tasks: usize,
        copy_log: usize,
        image_log: usize,
        resident_bytes: usize,
        evicted: u64,
    }
    let snap = |audit: &Audit| Snap {
        name: audit.name,
        layers: audit.layers,
        ops: audit.ops,
        tasks: audit.tasks,
        copy_log: audit.copy_log,
        image_log: audit.image_log,
        resident_bytes: audit.resident_bytes,
        evicted: audit.evicted,
    };
    let first = snap(&result.audits[first_index]);
    let last = snap(&result.audits[last_index]);
    let growth = |a: u64, b: u64| -> f64 {
        if a == 0 {
            if b == 0 { 1.0 } else { f64::INFINITY }
        } else {
            b as f64 / a as f64
        }
    };
    let layers = growth(u64::from(first.layers), u64::from(last.layers));
    let ops = growth(u64::from(first.ops), u64::from(last.ops));
    let tasks = growth(first.tasks as u64, last.tasks as u64);
    if layers > 1.25 && last.layers.saturating_sub(first.layers) > 32 {
        let level = if layers > 2.0 { Level::Critical } else { Level::Warn };
        result.find(
            level,
            last.name,
            "state-growth-layers",
            format!(
                "layers {} → {} (×{layers:.2}, audit points {} → {})",
                first.layers, last.layers, first.name, last.name
            ),
        );
    }
    if ops > 1.5 && last.ops.saturating_sub(first.ops) > 64 {
        result.find(
            Level::Warn,
            last.name,
            "state-growth-ops",
            format!("ops {} → {} (×{ops:.2})", first.ops, last.ops),
        );
    }
    if tasks > 1.25 && last.tasks > first.tasks + 1 {
        result.find(
            Level::Warn,
            last.name,
            "state-growth-tasks",
            format!("tasks {} → {}", first.tasks, last.tasks),
        );
    }
    let copy_growth = growth(first.copy_log as u64, last.copy_log as u64);
    if copy_growth > 1.5 && last.copy_log.saturating_sub(first.copy_log) > 64 {
        result.find(
            Level::Warn,
            last.name,
            "log-growth-copy",
            format!("copy_log {} → {}", first.copy_log, last.copy_log),
        );
    }
    let image_growth = growth(first.image_log as u64, last.image_log as u64);
    if image_growth > 1.5 && last.image_log.saturating_sub(first.image_log) > 256 {
        result.find(
            Level::Warn,
            last.name,
            "log-growth-image",
            format!("image_log {} → {}", first.image_log, last.image_log),
        );
    }
    if last.resident_bytes > first.resident_bytes + 48 * 1024 * 1024 {
        result.find(
            Level::Warn,
            last.name,
            "resident-growth",
            format!(
                "resident textures {:.1}MB → {:.1}MB",
                first.resident_bytes as f64 / (1024.0 * 1024.0),
                last.resident_bytes as f64 / (1024.0 * 1024.0)
            ),
        );
    }
    if last.evicted > first.evicted + 64 {
        result.find(
            Level::Warn,
            last.name,
            "cache-churn",
            format!("texture recycling {} → {}", first.evicted, last.evicted),
        );
    }
}
