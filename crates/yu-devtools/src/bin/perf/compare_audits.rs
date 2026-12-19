use super::*;

pub(super) fn compare_audits(result: &mut ScenarioResult, first_index: usize, last_index: usize) {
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
