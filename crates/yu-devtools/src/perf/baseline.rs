use std::path::Path;

use yu_format::json::Value as Json;

use super::result::Level;
use super::result::ScenarioResult;

pub(super) fn load_baseline(path: &Path) -> Json {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("failed to read baseline {}: {error}", path.display()));
    yu_format::json::parse(&text).unwrap_or_else(|error| panic!("failed to parse the baseline: {error}"))
}

pub(super) fn baseline_step<'a>(baseline: &'a Json, scenario: &str, step: &str) -> Option<&'a Json> {
    let scenarios = baseline.get("scenarios")?.as_array()?;
    let scenario = scenarios
        .iter()
        .filter_map(|s| s.get("name").and_then(Json::as_str).map(|name| (name, s)))
        .find_map(|(name, s)| (name == scenario).then_some(s))?;
    let steps = scenario.get("steps")?.as_array()?;
    steps
        .iter()
        .filter_map(|s| s.get("name").and_then(Json::as_str).map(|name| (name, s)))
        .find_map(|(name, s)| (name == step).then_some(s))
}

pub(super) fn compare_baseline(results: &mut [ScenarioResult], baseline: &Json) -> usize {
    let mut regressions = 0usize;
    for result in results.iter_mut() {
        for index in 0..result.steps.len() {
            let (scenario, name, warm, p50, p99, max) = {
                let step = &result.steps[index];
                (result.name, step.name, step.warm, step.p50_ms, step.p99_ms, step.max_ms)
            };
            let Some(base) = baseline_step(baseline, scenario, name) else {
                continue;
            };
            let regression_level = if warm { Level::Info } else { Level::Warn };
            let mut checks: Vec<(&'static str, f64, Level)> = Vec::new();
            if let Some(old) = base.get("p50_ms").and_then(Json::as_f64) {
                if old > 0.01 {
                    checks.push(("p50_ms", p50 / old, regression_level));
                }
            }
            if let Some(old) = base.get("p99_ms").and_then(Json::as_f64) {
                if old > 0.01 {
                    checks.push(("p99_ms", p99 / old, regression_level));
                }
            }
            if let Some(old) = base.get("max_ms").and_then(Json::as_f64) {
                if old > 0.01 {
                    checks.push(("max_ms", max / old, Level::Info));
                }
            }
            for (field, ratio, level) in checks {
                let old = base.get(field).and_then(Json::as_f64).unwrap_or(0.0);
                let current = match field {
                    "p50_ms" => p50,
                    "p99_ms" => p99,
                    _ => max,
                };
                if ratio > 1.25 && current - old > 1.0 {
                    regressions += 1;
                    result.find(
                        level,
                        name,
                        match field {
                            "p99_ms" => "regression-p99",
                            "max_ms" => "regression-max",
                            _ => "regression-p50",
                        },
                        format!("{field} {old:.2}ms → {current:.2}ms(×{ratio:.2}) @ {scenario}"),
                    );
                } else if ratio < 0.75 {
                    result.find(
                        Level::Info,
                        name,
                        match field {
                            "p99_ms" => "improvement-p99",
                            "max_ms" => "improvement-max",
                            _ => "improvement-p50",
                        },
                        format!("{field} {old:.2}ms → {current:.2}ms(×{ratio:.2}) @ {scenario}"),
                    );
                }
            }
        }
    }
    regressions
}
