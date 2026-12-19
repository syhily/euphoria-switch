use super::*;

#[derive(Clone, Copy, Default)]
pub(super) struct GlyphSnap {
    pub(super) misses: u64,
    pub(super) insertions: u64,
    pub(super) evictions: u64,
    pub(super) entries: usize,
}

pub(super) fn glyph_snap(engine: &Engine) -> GlyphSnap {
    engine
        .glyph_cache_stats()
        .map_or_else(GlyphSnap::default, |stats| GlyphSnap {
            misses: stats.misses,
            insertions: stats.insertions,
            evictions: stats.evictions,
            entries: stats.entries,
        })
}

#[derive(Clone, Copy, Default)]
pub(super) struct VaractSnap {
    pub(super) ops: u64,
    pub(super) bytes: u64,
}

pub(super) fn varact_snap(engine: &Engine) -> VaractSnap {
    let (ops, bytes) = engine.varact_op_stats();
    VaractSnap {
        ops: ops.iter().sum(),
        bytes,
    }
}

#[test]
pub(super) fn tick_peak_uses_one_frame_and_excludes_post_tick_asset_sweep() {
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
pub(super) fn render_phases_exclude_reused_frames_and_keep_peak_sample() {
    let mut stats = StepStats::new("test", false, false, 0);
    let phases = RenderPhases {
        plan_us: 2000,
        submit_us: 500,
        ..Default::default()
    };
    stats.observe_render(1, true, 2.5, Some(phases));
    stats.observe_render(2, false, 0.01, Some(phases));
    stats.observe_render(
        3,
        true,
        1.0,
        Some(RenderPhases {
            readback_us: 1000,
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
            submit_us: 1200,
            ..Default::default()
        }),
    );
    assert_eq!(stats.peak_submit.unwrap().frame, 4);
    assert_eq!(stats.peak_render.unwrap().frame, 1);
}
