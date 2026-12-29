#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

use yu_diag::Diag;
use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::engine::RealtimeClock;
use yu_engine::project::Project;
use yu_gfx::CompositorFrame;
use yu_render::core::TextComposer;
use yu_render::core::TextureStore;
use yu_render::driver::FrameRenderOutput;
use yu_render::driver::FrameRenderer;
use yu_test_support::soft::SoftRenderer;

struct CountingRenderer {
    inner: SoftRenderer,
    renders: Arc<AtomicUsize>,
}

impl FrameRenderer for CountingRenderer {
    fn text_composer(&mut self) -> &mut TextComposer {
        self.inner.text_composer()
    }

    fn reset(&mut self) {
        self.inner.reset();
    }

    fn preload_assets(&mut self, keys: &[Vec<u8>]) -> (u64, u64) {
        self.inner.preload_assets(keys)
    }

    fn asset_cached(&self, key: &[u8]) -> bool {
        self.inner.asset_cached(key)
    }

    fn prefetch_assets(&mut self, keys: &[Vec<u8>]) -> u64 {
        self.inner.prefetch_assets(keys)
    }

    fn prefetch_enabled(&self) -> bool {
        self.inner.prefetch_enabled()
    }

    fn warm_text(&mut self) {
        self.inner.warm_text();
    }

    fn textures_mut(&mut self) -> &mut TextureStore {
        self.inner.textures_mut()
    }

    fn render(&mut self, frame: &CompositorFrame) -> Result<FrameRenderOutput, Diag> {
        self.renders.fetch_add(1, Ordering::SeqCst);
        self.inner.render(frame)
    }
}

fn counting_engine(skip: bool, tag: &str) -> (Engine, Arc<AtomicUsize>, PathBuf) {
    let root = std::env::temp_dir().join(format!("yu-logic-catchup-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    yu_test_support::synthetic::write_engine_fixture(&root).unwrap();
    let project = Project::discover(&root, None).unwrap();
    let opts = EngineOptions {
        render: true,
        ..EngineOptions::default()
    };
    let tuning = opts.tuning;
    let renders = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&renders);
    let mut engine = Engine::with_renderer(project, opts, move |store| CountingRenderer {
        inner: SoftRenderer::new_with_tuning(store, tuning),
        renders: counter,
    })
    .unwrap();
    engine.tick().unwrap();
    engine.vm.as_mut().unwrap().set_fps(60, skip);
    engine.vm.as_mut().unwrap().take_skip();
    assert_eq!(engine.vm.as_ref().unwrap().fps_skip(), skip);
    (engine, renders, root)
}

#[test]
fn long_gap_advances_full_wall_time() {
    let t0 = Instant::now();
    let mut clock = RealtimeClock::new(t0);
    let (now_ms, delta_ms) = clock.advance(t0 + Duration::from_millis(700));
    assert_eq!((now_ms, delta_ms), (700, 700));
}

#[test]
fn pause_reset_discards_without_rewinding() {
    let t0 = Instant::now();
    let mut clock = RealtimeClock::new(t0);
    let (before, _) = clock.advance(t0 + Duration::from_millis(100));
    assert_eq!(before, 100);

    clock.reset(t0 + Duration::from_secs(5));
    let (after, delta_ms) = clock.advance(t0 + Duration::from_secs(5) + Duration::from_millis(16));
    assert_eq!(after, 116);
    assert_eq!(delta_ms, 16);
}

#[test]
fn sixty_hz_microseconds_average_to_one_second() {
    let t0 = Instant::now();
    let mut clock = RealtimeClock::new(t0);
    let mut sum = 0u32;
    for i in 1..=60u32 {
        let (_, delta_ms) = clock.advance(t0 + Duration::from_micros(16_667 * u64::from(i)));
        sum += delta_ms;
    }
    assert_eq!(clock.last_ms, 1000, "60×16.667ms should round to 1000ms");
    assert_eq!(
        sum, 1000,
        "the sum of per-frame increments must equal the total advance; no lost milliseconds"
    );
}

#[test]
fn fps_skip_catches_up_logic_ticks_at_half_rate_rendering() {
    let (mut engine, renders, root) = counting_engine(true, "catchup");
    engine.reset_realtime_clock();
    let t0 = Instant::now();
    let frame0 = engine.frame;
    let render0 = renders.load(Ordering::SeqCst);

    for i in 1..=20u64 {
        engine.tick_realtime_at(t0 + Duration::from_millis(50 * i)).unwrap();
    }

    assert_eq!(
        engine.frame - frame0,
        60,
        "20 outer ticks at 50ms must run 60 logic ticks at 60Hz target"
    );
    assert!(
        renders.load(Ordering::SeqCst) - render0 <= 20,
        "logic-only catch-up ticks must not render"
    );
    assert!(engine.vm.as_ref().unwrap().fps_skip());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn without_fps_skip_realtime_ticks_run_one_logic_step_per_tick() {
    let (mut engine, renders, root) = counting_engine(false, "noskip");
    engine.reset_realtime_clock();
    let t0 = Instant::now();
    let frame0 = engine.frame;
    let render0 = renders.load(Ordering::SeqCst);

    for i in 1..=20u64 {
        engine.tick_realtime_at(t0 + Duration::from_millis(50 * i)).unwrap();
    }

    assert_eq!(engine.frame - frame0, 20);
    assert!(renders.load(Ordering::SeqCst) - render0 <= 20);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn fps_skip_stall_is_capped_without_followup_burst() {
    let (mut engine, _, root) = counting_engine(true, "stall");
    engine.reset_realtime_clock();
    let t0 = Instant::now();
    let frame0 = engine.frame;

    engine.tick_realtime_at(t0 + Duration::from_secs(10)).unwrap();
    let after_stall = engine.frame - frame0;
    assert_eq!(after_stall, 8);

    let before_next = engine.frame;
    engine
        .tick_realtime_at(t0 + Duration::from_secs(10) + Duration::from_millis(1))
        .unwrap();
    assert!(engine.frame - before_next <= 2);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn fixed_tick_keeps_single_logic_step_with_persistent_fps_skip() {
    let (mut engine, _, root) = counting_engine(true, "fixed-tick");
    let frame0 = engine.frame;

    for _ in 0..5 {
        engine.tick().unwrap();
    }

    assert_eq!(engine.frame - frame0, 5);
    assert!(engine.vm.as_ref().unwrap().fps_skip());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn fps_skip_below_outer_rate_keeps_target_pacing_and_skips_idle_outer_frames() {
    let (mut engine, _, root) = counting_engine(true, "low-fps");
    engine.vm.as_mut().unwrap().set_fps(30, true);
    engine.vm.as_mut().unwrap().take_skip();
    engine.reset_realtime_clock();
    let frame0 = engine.frame;
    let t0 = Instant::now();
    let mut non_rendered = 0u32;

    for i in 1..=60u64 {
        let out = engine.tick_realtime_at(t0 + Duration::from_micros(i * 16_667)).unwrap();
        if !out.report.rendered {
            non_rendered += 1;
        }
    }

    let logic_steps = engine.frame - frame0;
    assert!(
        (25..=35).contains(&logic_steps),
        "30Hz target at 60Hz outer rate should run ~30 logic steps, got {logic_steps}"
    );
    assert!(
        non_rendered >= 20,
        "outer frames without a due logic step must skip logic/render, got {non_rendered}"
    );
    let _ = std::fs::remove_dir_all(root);
}
