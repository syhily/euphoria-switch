mod scenario;
mod step;

use std::time::SystemTime;
use std::time::UNIX_EPOCH;

pub(super) use scenario::overall;
pub use scenario::scenario_json;
pub use step::step_json;
use yu_format::json::Value as Json;

use crate::perf::options::Options;
use crate::perf::result::ScenarioResult;

pub fn build_report(results: &[ScenarioResult], opts: &Options) -> Json {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut counts = [0u64; 3];
    for result in results {
        for finding in &result.findings {
            counts[finding.level as usize] += 1;
        }
    }
    json_obj(vec![
        ("root", json_str(opts.root.display().to_string())),
        ("tool", json_str("euphoria-perf")),
        ("timestamp_unix", json_num(timestamp as f64)),
        ("unfused", Json::Bool(opts.unfused)),
        ("native_profile", Json::Bool(opts.native_profile)),
        ("graphics_profile", Json::Bool(opts.graphics_profile)),
        ("gpu", Json::Bool(opts.gpu)),
        (
            "pump_cap",
            opts.pump_cap.map(|cap| json_num(cap as f64)).unwrap_or(Json::Null),
        ),
        (
            "script_clock",
            json_str(format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
                opts.clock.year,
                opts.clock.month,
                opts.clock.day,
                opts.clock.hour,
                opts.clock.minute,
                opts.clock.second
            )),
        ),
        (
            "summary",
            json_obj(vec![
                ("info", json_num(counts[0] as f64)),
                ("warn", json_num(counts[1] as f64)),
                ("critical", json_num(counts[2] as f64)),
            ]),
        ),
        ("scenarios", Json::Array(results.iter().map(scenario_json).collect())),
    ])
}

pub fn json_num(value: f64) -> Json {
    Json::Number(if value.is_finite() { value } else { 0.0 })
}

pub(super) fn json_str(value: impl Into<String>) -> Json {
    Json::String(value.into())
}

pub(super) fn json_obj(pairs: Vec<(&str, Json)>) -> Json {
    Json::Object(pairs.into_iter().map(|(key, value)| (key.to_string(), value)).collect())
}
