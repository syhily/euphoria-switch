#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::time::Instant;

use euphoria_switch::display_flow::DisplayFlow;
use euphoria_switch::horizon::pad::InputDevices;
use euphoria_switch::horizon::pad::InputSnapshot;
use euphoria_switch::horizon::pad::PadInput;
use euphoria_switch::horizon::pad::PadIo;
use euphoria_switch::horizon::pad::PadState;
use euphoria_switch::horizon::touch::TouchScreen;
use yu_engine::engine::Engine;
use yu_vm::screen_state::ScreenKind;

const TAG: &str = "[DEBUG-blg]";

struct PadFrame {
    buttons: u64,
    stick_y: i32,
    right_y: i32,
}

struct ChanPadIo(std::sync::mpsc::Receiver<PadFrame>, PadFrame);

impl PadIo for ChanPadIo {
    fn update(&mut self, s: &mut PadState) {
        s.buttons_old = s.buttons_cur;
        while let Ok(v) = self.0.try_recv() {
            self.1 = v;
        }
        s.buttons_cur = self.1.buttons;
        s.sticks[0].y = self.1.stick_y;
        s.sticks[1].y = self.1.right_y;
    }
}

struct Rig {
    engine: Engine,
    devices: InputDevices,
    flow: DisplayFlow,
    save_root: std::path::PathBuf,
    tx: std::sync::mpsc::Sender<PadFrame>,
    tick: u64,
}

impl Rig {
    fn boot(with_sheet: bool, gpu: bool) -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize().unwrap();
        let game = yu_test_support::game_root(&root);
        let save_root = root.join(format!("target/switch-backlog-probe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&save_root);
        std::fs::create_dir_all(&save_root).unwrap();
        let sheet = with_sheet.then(|| {
            yu_font::SheetBytes::new(std::fs::read(root.join("target/switch-translate/glyph-sheet.yugs")).unwrap())
        });
        let mut options = yu_engine::engine::EngineOptions {
            save_root: Some(save_root.clone()),
            glyph_sheet: sheet,
            ..Default::default()
        };
        let project = yu_engine::project::Project::discover(&game, None).unwrap();
        let engine = if gpu {
            options.tuning.raster_simple_layers = true;
            options.tuning.exact_carry_relaxed = true;
            options.tuning.screen_prefix_reuse = true;
            options.tuning.glyph_prefetch_workers = 2;
            options.tuning.glyph_cache_mp = 2;
            options.font_bytes = vec![std::sync::Arc::new(
                std::fs::read(root.join("target/switch-translate/misans-subset.ttf")).unwrap(),
            )];
            options.gpu_context = Some(
                yu_render::wgpu::GpuContext::new(&yu_render::wgpu::DeviceOptions::default()).expect("GPU adapter"),
            );
            yu_engine::engine::Engine::new(project, options).unwrap()
        } else {
            let tuning = options.tuning;
            yu_engine::engine::Engine::with_renderer(project, options, move |store| {
                yu_test_support::soft::SoftRenderer::new_with_tuning(store, tuning)
            })
            .unwrap()
        };
        let (tx, rx) = std::sync::mpsc::channel::<PadFrame>();
        let pad = PadInput::with_io(Box::new(ChanPadIo(
            rx,
            PadFrame {
                buttons: 0,
                stick_y: 0,
                right_y: 0,
            },
        )));
        let devices = InputDevices::with_parts(TouchScreen::default(), pad, true, || true);
        Self {
            engine,
            devices,
            flow: DisplayFlow::new(1024, 768),
            save_root,
            tx,
            tick: 0,
        }
    }

    fn step(&mut self, buttons: u64, stick_y: i32) -> yu_engine::engine::FrameReport {
        self.step_right(buttons, stick_y, 0)
    }

    fn step_right(&mut self, buttons: u64, stick_y: i32, right_y: i32) -> yu_engine::engine::FrameReport {
        let _ = self.tx.send(PadFrame {
            buttons,
            stick_y,
            right_y,
        });
        let snapshot = self.devices.poll_with(false);
        let snapshot = InputSnapshot {
            buttons: snapshot.buttons,
            axes: snapshot.axes,
            touch: None,
            touch2: None,
            quit: snapshot.quit,
            suspended: snapshot.suspended,
        };
        self.flow.apply_snapshot(snapshot, (1280, 720), &mut self.engine);
        self.tick += 1;
        self.engine.tick().unwrap().report
    }

    fn idle(&mut self, ticks: usize) -> (usize, u128) {
        let mut rendered = 0;
        let mut slowest = 0;
        for _ in 0..ticks {
            let started = Instant::now();
            let report = self.step(0, 0);
            slowest = slowest.max(started.elapsed().as_millis());
            rendered += usize::from(report.rendered);
        }
        (rendered, slowest)
    }

    fn slot(&mut self, slot: u8, hold: usize) {
        let mask = slot_mask(slot);
        for _ in 0..hold {
            self.step(mask, 0);
        }
        self.step(0, 0);
    }

    fn click(&mut self, x: i64, y: i64) -> usize {
        self.engine.set_cursor(x, y);
        self.engine.set_input("MOUSE_L", true);
        let mut rendered = 0;
        for _ in 0..3 {
            rendered += usize::from(self.step(0, 0).rendered);
        }
        self.engine.set_input("MOUSE_L", false);
        for _ in 0..10 {
            rendered += usize::from(self.step(0, 0).rendered);
        }
        rendered
    }

    fn overlay(&self) -> Option<ScreenKind> {
        self.engine.ui_screen_state().and_then(|s| s.overlay())
    }

    fn base(&self) -> ScreenKind {
        self.engine.ui_screen_state().map_or(ScreenKind::Title, |s| s.base())
    }

    fn screen_has(&self, needle: &str) -> bool {
        self.engine.last_frame().is_some_and(|f| {
            f.passes
                .iter()
                .filter(|p| matches!(p.target, yu_gfx::PassTarget::Screen))
                .flat_map(|p| &p.ops)
                .any(|op| match op {
                    yu_gfx::Op::Layer(l) => l.visible && l.id.display().contains(needle),
                    _ => false,
                })
        })
    }

    fn shape(&self) -> (usize, usize, usize) {
        self.engine.last_frame().map_or((0, 0, 0), |f| {
            let ops = f
                .passes
                .iter()
                .filter(|p| matches!(p.target, yu_gfx::PassTarget::Screen))
                .map(|p| p.ops.len())
                .sum();
            (ops, f.text_draws.len(), f.layers.len())
        })
    }

    fn counters(&self) -> String {
        [
            "MOUSE_L", "MOUSE_R", "MOUSE_U", "MOUSE_D", "KEY_A", "KEY_BS", "KEY_CTRL",
        ]
        .iter()
        .map(|name| {
            let code = yu_model::input::button_code(name.strip_prefix("KEY_").unwrap_or(name)).unwrap();
            format!("{name}={}", self.engine.input_counter(i64::from(code)).unwrap_or(0))
        })
        .collect::<Vec<_>>()
        .join(" ")
    }

    fn surface_stats(&self) -> String {
        let Some(renderer) = self.engine.wgpu_renderer() else {
            return String::new();
        };
        let s = renderer.surface_stats();
        format!(
            "created={} reused={} released={} live={} live_bytes={} pooled={} pooled_bytes={}",
            s.created, s.reused, s.released, s.live_surfaces, s.live_bytes, s.pooled, s.pooled_bytes
        )
    }

    fn text_layers(&self) -> usize {
        self.engine.last_frame().map_or(0, |f| {
            f.text_draws
                .iter()
                .map(|d| &d.target)
                .collect::<std::collections::BTreeSet<_>>()
                .len()
        })
    }

    fn state(&self) -> String {
        let (ops, texts, layers) = self.shape();
        let overlay = self.overlay().map_or_else(|| "-".to_string(), |k| format!("{k:?}"));
        let cursor = self.engine.cursor();
        format!(
            "t={} ov={overlay} ops={ops} text={texts} layers={layers} eng_cursor=({},{}) sheet_hits={} sheet_misses={} {}",
            self.tick,
            cursor.0,
            cursor.1,
            yu_font::sheet_hits(),
            yu_font::sheet_misses(),
            self.counters()
        )
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.save_root);
    }
}

fn slot_mask(slot: u8) -> u64 {
    euphoria_switch::gamepad::PHYSICAL_BUTTONS
        .iter()
        .find(|(s, _)| *s == slot)
        .map_or(0, |(_, m)| *m)
}

fn enter_gameplay(rig: &mut Rig) {
    for _ in 0..600 {
        rig.step(0, 0);
    }
    for _ in 0..40 {
        rig.click(820, 405);
        if rig.base() == ScreenKind::Title && rig.screen_has("ES.TITLE.BTN.START") {
            break;
        }
    }
    for _ in 0..120 {
        rig.step(0, 0);
    }
    rig.click(777, 415);
    rig.engine.set_input("KEY_ENTER", true);
    for _ in 0..3 {
        rig.step(0, 0);
    }
    rig.engine.set_input("KEY_ENTER", false);
    for _ in 0..40 {
        rig.step(0, 0);
    }
    for _ in 0..150 {
        if rig.base() == ScreenKind::GameMain && rig.overlay().is_none() && rig.screen_has("BT.ONES.GAMEMAIN.BTN.MENU")
        {
            break;
        }
        rig.click(512, 450);
    }
    println!("{TAG} entered gameplay {}", rig.state());
}

fn styles_log_summary(path: &Path) {
    let Ok(text) = std::fs::read_to_string(path) else {
        println!("{TAG} styles log: none written");
        return;
    };
    let mut by_style: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let mut parts = line.split('\t');
        let family = parts.next().unwrap_or("?");
        let style = parts.take(3).collect::<Vec<_>>().join("x");
        *by_style.entry(format!("{family} {style}")).or_default() += 1;
    }
    println!(
        "{TAG} styles log {}: {} distinct misses",
        path.display(),
        text.lines().count()
    );
    for (style, count) in by_style {
        println!("{TAG}   miss {style}: {count}");
    }
}

fn run(with_sheet: bool, gpu: bool) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize().unwrap();
    let styles_log = root.join("target/switch-backlog-styles.log");
    let _ = std::fs::remove_file(&styles_log);
    // SAFETY: the test process is single-threaded here and owns its environment.
    unsafe { std::env::set_var("YU_GLYPH_STYLES_LOG", &styles_log) };
    println!("{TAG} ===== sheet={with_sheet} gpu={gpu} =====");
    let mut rig = Rig::boot(with_sheet, gpu);
    let started = Instant::now();
    enter_gameplay(&mut rig);
    styles_log_summary(&styles_log);
    let _ = std::fs::remove_file(&styles_log);

    let (rendered, _) = rig.idle(30);
    println!("{TAG} story idle 30: rendered={rendered}");
    let clicks: Vec<usize> = (0..4).map(|_| rig.click(512, 450)).collect();
    println!("{TAG} story clicks rendered per click: {clicks:?}");

    let t0 = rig.tick;
    let started = Instant::now();
    rig.slot(7, 2);
    let mut first_log = None;
    let mut last_change = rig.tick;
    let mut prev = rig.shape();
    let mut slowest = 0;
    let mut rendered = 0;
    let mut heaviest = (0.0f64, String::new());
    for _ in 0..400 {
        let t = Instant::now();
        let report = rig.step(0, 0);
        slowest = slowest.max(t.elapsed().as_millis());
        rendered += usize::from(report.rendered);
        if report.render_ms > heaviest.0 {
            heaviest = (
                report.render_ms,
                format!(
                    "tick={}ms render={}ms passes={} ops={} layers={} visible={} skipped={}",
                    report.tick_ms,
                    report.render_ms,
                    report.passes,
                    report.ops,
                    report.layers,
                    report.visible,
                    report.skipped
                ),
            );
        }
        if rig.overlay() == Some(ScreenKind::Log) && first_log.is_none() {
            first_log = Some(rig.tick - t0);
        }
        if rig.shape() != prev {
            last_change = rig.tick - t0;
            prev = rig.shape();
        }
    }
    println!(
        "{TAG} open: first_log_after={first_log:?} ticks, last_change_after={last_change} ticks, rendered={rendered}, wall={}ms slowest={slowest}ms",
        started.elapsed().as_millis()
    );
    println!("{TAG} open heaviest frame: {}", heaviest.1);
    println!(
        "{TAG} in-log {} text_layers={} {}",
        rig.state(),
        rig.text_layers(),
        rig.surface_stats()
    );
    styles_log_summary(&styles_log);
    let _ = std::fs::remove_file(&styles_log);

    for (name, right) in [
        ("scroll-down", -32767),
        ("scroll-up", 32767),
        ("scroll-up-again", 32767),
    ] {
        let before = rig.surface_stats();
        let mut rendered = 0;
        let mut slowest = 0;
        let mut wall = 0u128;
        for _ in 0..40 {
            let t = Instant::now();
            let report = rig.step_right(0, 0, right);
            wall += t.elapsed().as_millis();
            slowest = slowest.max(t.elapsed().as_millis());
            rendered += usize::from(report.rendered);
        }
        println!("{TAG} {name} 40 ticks: rendered={rendered} wall={wall}ms slowest={slowest}ms");
        println!("{TAG}   before: {before}");
        println!(
            "{TAG}   after:  {} text_layers={}",
            rig.surface_stats(),
            rig.text_layers()
        );
    }

    let (rendered, slowest) = rig.idle(60);
    println!(
        "{TAG} in-log idle 60: rendered={rendered} slowest={slowest}ms sheet_misses={}",
        yu_font::sheet_misses()
    );

    let t0 = rig.tick;
    rig.slot(1, 3);
    let mut closed = None;
    let mut changes = 0;
    let mut prev = rig.shape();
    let mut rendered = 0;
    let started = Instant::now();
    let mut slowest = 0;
    let misses_at_close = yu_font::sheet_misses();
    for _ in 0..300 {
        let t = Instant::now();
        let report = rig.step(0, 0);
        slowest = slowest.max(t.elapsed().as_millis());
        rendered += usize::from(report.rendered);
        if rig.overlay().is_none() {
            closed = Some(rig.tick - t0);
            break;
        }
        if rig.shape() != prev {
            changes += 1;
            prev = rig.shape();
        }
    }
    println!(
        "{TAG} close with B: closed_after={closed:?} ticks, changes={changes}, rendered={rendered}, wall={}ms slowest={slowest}ms",
        started.elapsed().as_millis()
    );
    println!("{TAG} post-close {}", rig.state());
    styles_log_summary(&styles_log);

    let (rendered, slowest) = rig.idle(90);
    println!(
        "{TAG} post-close idle 90: rendered={rendered} slowest={slowest}ms sheet_misses_during_close_and_idle={}  <-- auto-advance detector",
        yu_font::sheet_misses() - misses_at_close
    );
    println!("{TAG} post-idle {}", rig.state());

    for (name, stick) in [("up", 32767), ("down", -32767)] {
        let mut rendered = 0;
        let mut moved = 0;
        let mut prev_cursor = rig.engine.cursor();
        let mut slowest = 0;
        for _ in 0..60 {
            let t = Instant::now();
            let report = rig.step(0, stick);
            slowest = slowest.max(t.elapsed().as_millis());
            rendered += usize::from(report.rendered);
            let cursor = rig.engine.cursor();
            moved += usize::from(cursor != prev_cursor);
            prev_cursor = cursor;
        }
        println!("{TAG} stick-{name} 60: rendered={rendered} cursor_moved={moved} slowest={slowest}ms");
        println!("{TAG}   {}", rig.state());
    }
    let rendered = rig.click(512, 450);
    println!("{TAG} click after stick: rendered={rendered}  <-- normal-advance detector");
    println!("{TAG} final {}", rig.state());
    styles_log_summary(&styles_log);
    assert!(
        rig.engine.script_errors().is_empty(),
        "{:?}",
        rig.engine.script_errors()
    );
}

#[test]
#[ignore = "requires local game data"]
fn backlog_probe_with_sheet() {
    run(true, false);
}

#[test]
#[ignore = "requires local game data"]
fn backlog_probe_gpu_switch_tuning() {
    run(true, true);
}
