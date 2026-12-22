#![allow(clippy::unwrap_used)]

use yu_devtools::perf::Level;
use yu_devtools::perf::ScenarioResult;
use yu_devtools::perf::StepStats;
use yu_devtools::perf::build_report;
use yu_devtools::perf::json_num;
use yu_devtools::perf::parse_args;
use yu_devtools::perf::replay_clock;
use yu_devtools::perf::scenario_json;
use yu_devtools::perf::step_json;
use yu_engine::engine::FrameReport;
use yu_format::json::Value as Json;
use yu_render::core::RenderPhases;

#[test]
fn replay_clock_checks_time_fields() {
    assert_eq!(replay_clock("01:02:03").unwrap().minute, 2);

    for invalid in ["24:00:00", "12:60:00", "12:12:60", "12:00", "12:00:00:01"] {
        assert!(replay_clock(invalid).is_none());
    }
}

#[test]
fn report_identifies_budget_and_backend_for_semantic_comparisons() {
    let defaults = build_report(&[], &parse_args(std::iter::empty()));

    assert_eq!(defaults.get("pump_cap"), Some(&Json::Null));

    assert_eq!(defaults.get("gpu"), Some(&Json::Bool(false)));

    let args = ["--gpu", "--pump-cap", "200000", "--unfused"]
        .into_iter()
        .map(String::from);

    let report = build_report(&[], &parse_args(args));

    assert_eq!(report.get("pump_cap").and_then(Json::as_u64), Some(200_000));

    assert_eq!(report.get("gpu"), Some(&Json::Bool(true)));

    assert_eq!(report.get("unfused"), Some(&Json::Bool(true)));
}

#[test]
fn native_profile_reports_mode_and_rejects_command_tracing() {
    let report = build_report(&[], &parse_args(["--native-profile".to_string()].into_iter()));

    assert_eq!(report.get("native_profile"), Some(&Json::Bool(true)));

    for flag in ["--vm-profile", "--aot-profile"] {
        let args = [flag, "--native-profile"].into_iter().map(String::from);

        assert!(std::panic::catch_unwind(|| parse_args(args)).is_err());
    }
}

#[test]
fn native_report_ranks_sites_and_checks_chain_totals() {
    let mut sample = yu_vm::vm::NativeProfile::default();

    sample.blocks.extend([((7, 8), 1), ((9, 4), 2)]);

    sample.edges.insert(((9, 4), (7, 8)), 1);

    sample.exits.insert(((7, 9), "planned"), 2);

    sample.lengths.extend([(1, 1), (2, 1)]);

    let mut result = ScenarioResult::new("example");

    result.aot.native_blocks = 3;

    result.aot.native_chains = 2;

    result.native_profiles.push(("warm-boot", sample));

    result.check_native_profiles();

    assert!(result.findings.is_empty());

    let json = scenario_json(&result);

    let step = &json.get("native_profiles").and_then(Json::as_array).unwrap()[0];

    assert_eq!(step.get("step").and_then(Json::as_str), Some("warm-boot"));

    let blocks = step.get("blocks").and_then(Json::as_array).unwrap();

    assert_eq!(blocks[0].get("script").and_then(Json::as_u64), Some(9));

    assert_eq!(blocks[0].get("hits").and_then(Json::as_u64), Some(2));

    result.native_profiles[0].1.edges.clear();

    result.check_native_profiles();

    assert!(result.findings.iter().any(|f| f.level == Level::Critical));
}

#[test]
fn tick_peak_uses_one_frame_and_excludes_post_tick_asset_sweep() {
    let mut stats = StepStats::new("close-0", false, false, 0);

    for (frame, tick_ms, pump_ms, tick_preload_ms, build_ms, preload_ms) in [
        (1, 10.0, 3.0, 2.0, 4.0, 2.0),
        (2, 20.0, 15.0, 1.0, 2.0, 9.0),
        (3, 19.0, 16.0, 0.0, 1.0, 0.0),
    ] {
        let report = FrameReport {
            frame,

            ms: tick_ms,

            tick_ms,

            pump_ms,

            tick_preload_ms,

            ..Default::default()
        };

        stats.push(&report, tick_ms, build_ms, preload_ms);
    }

    let step = step_json(&stats.finish(
        Default::default(),
        Default::default(),
        Default::default(),
        Default::default(),
    ));

    let peak = step.get("peak_tick").unwrap();

    for (key, value) in [
        ("frame", 2),
        ("pump_ms", 15),
        ("outside_pump_ms", 2),
        ("build_ms", 2),
        ("tick_preload_ms", 1),
        ("sweep_ms", 8),
    ] {
        assert_eq!(peak.get(key).and_then(Json::as_u64), Some(value), "{key}");
    }

    assert_eq!(step.get("mean_vm_ms"), Some(&json_num(13.0)));
}

#[test]
fn render_phases_exclude_reused_frames_and_keep_peak_sample() {
    let mut stats = StepStats::new("test", false, false, 0);

    let phases = RenderPhases {
        timing: yu_render::core::RenderTiming {
            plan_us: 2000,
            submit_us: 500,
            ..Default::default()
        },
        ..Default::default()
    };

    stats.observe_render(1, true, 2.5, Some(phases));

    stats.observe_render(2, false, 0.01, Some(phases));

    stats.observe_render(
        3,
        true,
        1.0,
        Some(RenderPhases {
            timing: yu_render::core::RenderTiming {
                readback_us: 1000,
                ..Default::default()
            },
            ..Default::default()
        }),
    );

    assert_eq!(stats.rendered_frames, 2);

    assert_eq!(stats.phases, [2.0, 0.0, 1.5, 0.0]);

    let peak = stats.peak_render.unwrap();

    assert_eq!((peak.frame, peak.phases), (1, phases));

    stats.observe_render(
        4,
        true,
        1.5,
        Some(RenderPhases {
            timing: yu_render::core::RenderTiming {
                submit_us: 1200,
                ..Default::default()
            },
            ..Default::default()
        }),
    );

    assert_eq!(stats.peak_submit.unwrap().frame, 4);

    assert_eq!(stats.peak_render.unwrap().frame, 1);
}
