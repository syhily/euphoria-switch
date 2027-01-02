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
use yu_render::core::TextureStore;
use yu_render::driver::FrameRenderOutput;
use yu_render::driver::FrameRenderer;
use yu_test_support::soft::SoftRenderer;

#[derive(Default)]
struct Counts {
    renders: AtomicUsize,
    preloads: AtomicUsize,
}

struct CountingRenderer {
    inner: SoftRenderer,
    counts: Arc<Counts>,
}

impl FrameRenderer for CountingRenderer {
    fn text_composer(&mut self) -> yu_render::driver::TextComposerRef<'_> {
        yu_render::driver::TextComposerRef::Owned(self.inner.text_composer())
    }

    fn reset(&mut self) {
        self.inner.reset();
    }

    fn preload_assets(&mut self, keys: &[Vec<u8>]) -> (u64, u64) {
        if !keys.is_empty() {
            self.counts.preloads.fetch_add(1, Ordering::SeqCst);
        }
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
        self.counts.renders.fetch_add(1, Ordering::SeqCst);
        self.inner.render(frame)
    }
}

fn counting_engine(skip: bool, tag: &str) -> (Engine, Arc<Counts>, PathBuf) {
    let root = std::env::temp_dir().join(format!("yu-realtime-pacing-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    yu_test_support::synthetic::write_engine_fixture(&root).unwrap();
    let project = Project::discover(&root, None).unwrap();
    let opts = EngineOptions {
        render: true,
        ..EngineOptions::default()
    };
    let tuning = opts.tuning;
    let counts = Arc::new(Counts::default());
    let shared = Arc::clone(&counts);
    let mut engine = Engine::with_renderer(project, opts, move |store| CountingRenderer {
        inner: SoftRenderer::new_with_tuning(store, tuning),
        counts: shared,
    })
    .unwrap();
    engine.tick().unwrap();
    engine.vm.as_mut().unwrap().clock.set_fps(60, skip);
    engine.vm.as_mut().unwrap().clock.take_skip();
    assert_eq!(engine.vm.as_ref().unwrap().clock.fps_skip(), skip);
    assert_eq!(engine.script_fps_skip(), Some((60, skip)));
    (engine, counts, root)
}

fn make_dirty(engine: &mut Engine, alpha: i64) {
    let cg_args = [
        yu_model::event::ArgValue::new(0, yu_model::value::Value::Str(b"PACING_TEST".to_vec())),
        yu_model::event::ArgValue::new(5, yu_model::value::Value::Int(alpha)),
        yu_model::event::ArgValue::new(29, yu_model::value::Value::Str(b"pacing_test.png".to_vec())),
        yu_model::event::ArgValue::new(6, yu_model::value::Value::Int(1)),
        yu_model::event::ArgValue::new(7, yu_model::value::Value::Int(1)),
        yu_model::event::ArgValue::new(1, yu_model::value::Value::Int(1)),
    ];
    let frame = engine.frame;
    engine
        .state
        .as_ref()
        .unwrap()
        .borrow_mut()
        .apply_cg_parts(b"PACING_TEST", None, &cg_args, frame, None, None);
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
fn realtime_ticks_run_one_logic_step_each_and_feed_wall_time_to_the_script() {
    let (mut engine, renders, root) = counting_engine(true, "one-step");
    engine.reset_realtime_clock();
    let t0 = Instant::now();
    let frame0 = engine.frame;
    let render0 = renders.renders.load(Ordering::SeqCst);

    for i in 1..=20u64 {
        engine.tick_realtime_at(t0 + Duration::from_millis(50 * i)).unwrap();
    }

    assert_eq!(
        engine.frame - frame0,
        20,
        "each realtime tick runs exactly one logic step regardless of fps_skip"
    );
    assert!(
        renders.renders.load(Ordering::SeqCst) - render0 <= 20,
        "unchanged frames still reuse the previous render"
    );
    assert_eq!(
        engine.vm.as_ref().unwrap().clock.now_ms(),
        1000,
        "the script sees the full 1000 ms of wall time, not a truncated step"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn without_fps_skip_realtime_ticks_run_one_logic_step_per_tick() {
    let (mut engine, renders, root) = counting_engine(false, "noskip");
    engine.reset_realtime_clock();
    let t0 = Instant::now();
    let frame0 = engine.frame;
    let render0 = renders.renders.load(Ordering::SeqCst);

    for i in 1..=20u64 {
        engine.tick_realtime_at(t0 + Duration::from_millis(50 * i)).unwrap();
    }

    assert_eq!(engine.frame - frame0, 20);
    assert!(renders.renders.load(Ordering::SeqCst) - render0 <= 20);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn realtime_stall_runs_one_logic_step_without_a_followup_burst() {
    let (mut engine, _, root) = counting_engine(true, "stall");
    engine.reset_realtime_clock();
    let t0 = Instant::now();
    let frame0 = engine.frame;

    engine.tick_realtime_at(t0 + Duration::from_secs(10)).unwrap();
    assert_eq!(engine.frame - frame0, 1, "a 10 s stall is one tick, never a burst");
    assert_eq!(engine.vm.as_ref().unwrap().clock.now_ms(), 10_000);

    let before_next = engine.frame;
    engine
        .tick_realtime_at(t0 + Duration::from_secs(10) + Duration::from_millis(1))
        .unwrap();
    assert_eq!(engine.frame - before_next, 1);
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
    assert!(engine.vm.as_ref().unwrap().clock.fps_skip());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn every_tick_path_retains_only_the_input_frame_of_the_next_tick() {
    let (mut engine, _, root) = counting_engine(true, "input-timeline");
    for _ in 0..50 {
        engine.tick().unwrap();
    }
    assert_eq!(
        engine.input_frames_retained(),
        2,
        "Engine::tick keeps only the current and next input frames"
    );
    for _ in 0..50 {
        engine.tick_realtime_skip_render().unwrap();
    }
    assert_eq!(
        engine.input_frames_retained(),
        2,
        "the realtime path prunes it as before"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn skip_render_tick_advances_logic_keeps_surface_and_preloads_new_assets() {
    let (mut engine, counts, root) = counting_engine(true, "skip-render");
    let frame0 = engine.frame;
    let surface0 = engine.render.last_surface.clone().unwrap();
    let renders0 = counts.renders.load(Ordering::SeqCst);
    let preloads0 = counts.preloads.load(Ordering::SeqCst);

    make_dirty(&mut engine, 1);
    engine.reset_realtime_clock();
    let t0 = Instant::now();
    engine
        .tick_realtime_skip_render_at(t0 + Duration::from_millis(16))
        .unwrap();

    assert_eq!(engine.frame, frame0 + 1, "the skip tick still advances the logic frame");
    assert_eq!(
        counts.renders.load(Ordering::SeqCst),
        renders0,
        "the skip tick must not call the renderer"
    );
    assert!(
        counts.preloads.load(Ordering::SeqCst) > preloads0,
        "a dirty skip tick still preloads the assets the next present needs"
    );
    let surface1 = engine.render.last_surface.clone().unwrap();
    assert_eq!(
        surface1.rgba, surface0.rgba,
        "the skip tick reuses the previous surface"
    );
    assert_eq!(
        engine.render.last_frame.as_ref().unwrap().frame,
        engine.frame - 1,
        "the skipped frame is not recorded as presented, so it stays dirty"
    );

    let out = engine.tick_realtime_at(t0 + Duration::from_millis(32)).unwrap();
    assert!(out.report.rendered, "the next realtime tick renders the dirty frame");
    assert_eq!(counts.renders.load(Ordering::SeqCst), renders0 + 1);
    assert_eq!(engine.render.last_frame.as_ref().unwrap().frame, engine.frame);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn skip_render_tick_on_an_unchanged_frame_does_not_preload_or_render() {
    let (mut engine, counts, root) = counting_engine(true, "skip-idle");
    let renders0 = counts.renders.load(Ordering::SeqCst);
    let preloads0 = counts.preloads.load(Ordering::SeqCst);
    engine.reset_realtime_clock();
    let t0 = Instant::now();

    engine
        .tick_realtime_skip_render_at(t0 + Duration::from_millis(16))
        .unwrap();

    assert_eq!(counts.renders.load(Ordering::SeqCst), renders0);
    assert_eq!(counts.preloads.load(Ordering::SeqCst), preloads0);
    let _ = std::fs::remove_dir_all(root);
}
