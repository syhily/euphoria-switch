use std::fs::File;
use std::hash::Hash;
use std::hash::Hasher;
use std::io::BufWriter;
use std::io::Write;
use std::time::Duration;
use std::time::Instant;

use euphoria_macos::present::MetalPresenter;
use euphoria_macos::window::MacWindow;
use yu_engine::engine::Engine;
use yu_engine::engine::Lifecycle;
use yu_render::wgpu::GpuContext;
use yu_vm::screen_state::ScreenKind;

use crate::metrics::ErrorLog;
use crate::metrics::Sample;
use crate::metrics::WindowStats;
use crate::tier::Tier;

pub(crate) const SCENARIOS: [&str; 10] = [
    "dialogue",
    "skip",
    "config",
    "saveload",
    "backlog",
    "cgmode",
    "movie",
    "title",
    "mixed",
    "lifecycle",
];

const TABS: [(i64, i64); 4] = [(240, 45), (392, 45), (548, 45), (724, 45)];
const TEXT_STABLE_FRAMES: u32 = 15;
const CLICK_X: i64 = 512;
const CLICK_Y: i64 = 450;
const START_X: i64 = 820;
const START_Y: i64 = 405;
const MAX_STUCK_ROUNDS: u32 = 40;
const STALL_FRAMES: u64 = 600;
const MAX_CHOICES: u32 = 12;

pub(crate) fn expected_screens(scenario: &str) -> &'static [(&'static str, &'static str)] {
    match scenario {
        "title" => &[("Title", ""), ("GameMain", "")],
        "config" => &[("GameMain", "Config")],
        "saveload" => &[("GameMain", "Save|Load|QuickSave|QuickLoad")],
        "backlog" => &[("GameMain", "Log|PrevSelect")],
        _ => &[("GameMain", "")],
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct BudgetOverrides {
    pub(crate) asset_cache_mb: Option<usize>,

    pub(crate) prefetch_mb: Option<usize>,

    pub(crate) cpu_pixel_budget_mb: Option<usize>,

    pub(crate) cpu_pixel_warm_ticks: Option<u64>,
}

impl BudgetOverrides {
    pub(crate) fn apply(&self, engine: &mut Engine) {
        if let Some(mib) = self.cpu_pixel_budget_mb
            && let Some(mut state) = engine.gfx_state_mut()
        {
            state.surfaces.set_cpu_pixel_budget(mib * 1024 * 1024);
        }
        if let Some(ticks) = self.cpu_pixel_warm_ticks
            && let Some(mut state) = engine.gfx_state_mut()
        {
            state.surfaces.set_cpu_pixel_warm_ticks(ticks);
        }
        if let Some(mib) = self.asset_cache_mb
            && let Some(renderer) = engine.wgpu_renderer_mut()
        {
            renderer.textures_mut().set_budget_bytes(mib * 1024 * 1024);
        }
        if let Some(mib) = self.prefetch_mb
            && let Some(renderer) = engine.wgpu_renderer_mut()
        {
            renderer.set_prefetch_budget_bytes(mib * 1024 * 1024);
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Options {
    pub(crate) present: bool,

    pub(crate) frame_interval: Option<Duration>,

    pub(crate) sample_every: Duration,

    pub(crate) stall_timeout: Duration,

    pub(crate) only: Vec<String>,

    pub(crate) budgets: BudgetOverrides,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RecyclePoint {
    pub(crate) iter: u32,

    pub(crate) metal_bytes: u64,

    pub(crate) footprint_bytes: u64,

    pub(crate) gpu_total: usize,

    pub(crate) gpu_cached_bytes: usize,

    pub(crate) rss_bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ScenarioStats {
    pub(crate) name: String,

    pub(crate) iters: u32,

    pub(crate) lines: u64,

    pub(crate) frames: u64,

    pub(crate) duration: Duration,

    pub(crate) line_latency_ms: Vec<f64>,

    pub(crate) recycle_points: Vec<RecyclePoint>,

    pub(crate) note: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextScope {
    Message,

    All,
}

type ScenarioBody = fn(&mut Soak, &Tier) -> Result<(), String>;

fn button_name(layer_id: &str) -> Option<String> {
    let rest = &layer_id[layer_id.find("ES.")?..];
    Some(rest[..rest.find('=').unwrap_or(rest.len())].to_string())
}

pub(crate) struct Soak {
    pub(crate) engine: Engine,

    pub(crate) presenter: MetalPresenter,

    pub(crate) ctx: GpuContext,

    pub(crate) window: MacWindow,

    pub(crate) options: Options,

    pub(crate) errors: ErrorLog,

    pub(crate) rows: Vec<Sample>,

    pub(crate) scenarios: Vec<ScenarioStats>,

    pub(crate) failures: Vec<String>,

    csv: Option<BufWriter<File>>,
    window_stats: WindowStats,
    started: Instant,
    last_sample: Instant,
    next_frame: Instant,
    scenario_started: Instant,
    scenario_deadline: Option<Instant>,
    scenario_cap: Duration,
    global_deadline: Instant,
    current: ScenarioStats,
    lines: u64,
    script_errors_total: u64,
    script_errors_seen: u64,
    present_errors: u64,
    line_hash: Option<u64>,
    pending_hash: Option<u64>,
    pending_last_op: Instant,
    quiet_frames: u32,
    text_scope: TextScope,
    last_advance: Option<Instant>,
    timed_out: bool,
    story_entered: bool,
    rng: u64,
}

impl Soak {
    pub(crate) fn new(
        engine: Engine,
        presenter: MetalPresenter,
        ctx: GpuContext,
        window: MacWindow,
        options: Options,
        errors: ErrorLog,
        csv: Option<BufWriter<File>>,
    ) -> Self {
        let now = Instant::now();
        Self {
            engine,
            presenter,
            ctx,
            window,
            options,
            errors,
            rows: Vec::new(),
            scenarios: Vec::new(),
            failures: Vec::new(),
            csv,
            window_stats: WindowStats::new(),
            started: now,
            last_sample: now,
            next_frame: now,
            scenario_started: now,
            scenario_deadline: None,
            scenario_cap: Duration::from_secs(3600),
            global_deadline: now + Duration::from_secs(24 * 3600),
            current: ScenarioStats::default(),
            lines: 0,
            script_errors_total: 0,
            script_errors_seen: 0,
            present_errors: 0,
            line_hash: None,
            pending_hash: None,
            pending_last_op: now,
            quiet_frames: 0,
            text_scope: TextScope::Message,
            last_advance: None,
            timed_out: false,
            story_entered: false,
            rng: 0x9e37_79b9_7f4a_7c15,
        }
    }

    pub(crate) fn run(&mut self, tier: &Tier, total: Duration) -> Result<(), String> {
        self.global_deadline = Instant::now() + total;
        self.scenario_cap = tier.scenario_cap;
        self.run_scenario("dialogue", tier, Self::scenario_dialogue);
        self.run_scenario("skip", tier, Self::scenario_skip);
        self.run_scenario("config", tier, Self::scenario_config);
        self.run_scenario("saveload", tier, Self::scenario_saveload);
        self.run_scenario("backlog", tier, Self::scenario_backlog);
        self.run_scenario("cgmode", tier, Self::scenario_cgmode);
        self.run_scenario("movie", tier, Self::scenario_movie);
        self.run_scenario("title", tier, Self::scenario_title);
        self.run_scenario("mixed", tier, Self::scenario_mixed);
        self.run_scenario("lifecycle", tier, Self::scenario_lifecycle);
        Ok(())
    }

    fn run_scenario(&mut self, name: &str, tier: &Tier, body: ScenarioBody) {
        if !self.options.only.is_empty() && !self.options.only.iter().any(|wanted| wanted == name) {
            return;
        }
        if Instant::now() >= self.global_deadline {
            return;
        }
        self.begin_scenario(name);
        eprintln!(
            "[soak] {name} start at {:.0}s (metal={} MiB footprint={} MiB)",
            self.started.elapsed().as_secs_f64(),
            self.rows.last().map_or(0, |r| r.metal_bytes) / 1_048_576,
            self.rows.last().map_or(0, |r| r.footprint_bytes) / 1_048_576
        );
        let result = body(self, tier);
        if let Err(error) = result {
            eprintln!("[soak] {name} aborted: {error}");
            self.failures.push(format!("{name}: {error}"));
            self.current.note = Some(error);
            self.hold("KEY_CTRL", false);
            if self.engine.lifecycle().is_terminal()
                && let Err(error) = self.restart_engine()
            {
                self.failures
                    .push(format!("{name}: restart after abort failed: {error}"));
            }
        }
        self.end_scenario();
        let stats = self.scenarios.last().cloned().unwrap_or_default();
        eprintln!(
            "[soak] {name} done: iters={} lines={} frames={} {:.0}s (metal={} MiB footprint={} MiB gpu={} MiB)",
            stats.iters,
            stats.lines,
            stats.frames,
            stats.duration.as_secs_f64(),
            self.rows.last().map_or(0, |r| r.metal_bytes) / 1_048_576,
            self.rows.last().map_or(0, |r| r.footprint_bytes) / 1_048_576,
            self.rows.last().map_or(0, |r| r.gpu_total as u64) / 1_048_576
        );
    }

    fn begin_scenario(&mut self, name: &str) {
        let now = Instant::now();
        self.current = ScenarioStats {
            name: name.to_string(),
            ..ScenarioStats::default()
        };
        self.lines = 0;
        self.line_hash = None;
        self.pending_hash = None;
        self.quiet_frames = 0;
        self.last_advance = None;
        self.text_scope = TextScope::Message;
        self.scenario_started = now;
        self.scenario_deadline = Some(now + self.scenario_cap);
        self.timed_out = false;
        self.sample(true);
    }

    fn end_scenario(&mut self) {
        self.current.duration = self.scenario_started.elapsed();
        self.current.lines = self.lines;
        self.sample(true);
        self.scenario_deadline = None;
        self.scenarios.push(std::mem::take(&mut self.current));
    }

    fn stop_requested(&self) -> bool {
        let now = Instant::now();
        now >= self.global_deadline || self.scenario_deadline.is_some_and(|deadline| now >= deadline)
    }

    fn step(&mut self) -> Result<(), String> {
        if self.stop_requested() {
            self.timed_out = true;
            return Ok(());
        }
        let started = Instant::now();
        self.answer_dialogs();
        self.window.pump_once();
        let tick = match self.engine.tick() {
            Ok(_) => started.elapsed(),
            Err(error) => {
                return Err(format!(
                    "tick failed at frame {}: {error}",
                    self.engine.last_report().frame
                ));
            }
        };
        self.answer_dialogs();
        self.track_script_errors();
        let present_started = Instant::now();
        if self.options.present && !self.window.is_minimized() {
            let (width, height) = self.window.backing_size();
            self.presenter.resize(&self.ctx.device, width, height);
            if let Err(error) = self.presenter.present(&self.ctx, &self.engine) {
                self.present_errors += 1;
                if self.present_errors <= 5 {
                    eprintln!("[soak] present failed: {error}");
                }
            }
        }
        let present = present_started.elapsed();
        self.window_stats.push(tick, present);
        self.current.frames += 1;
        self.observe_text();
        self.sample(false);
        let total = started.elapsed();
        if total > self.options.stall_timeout {
            return Err(format!(
                "stall: one frame took {:.1}s (limit {:?})",
                total.as_secs_f64(),
                self.options.stall_timeout
            ));
        }
        self.pace();
        Ok(())
    }

    fn steps(&mut self, count: u32) -> Result<(), String> {
        for _ in 0..count {
            self.step()?;
            if self.timed_out {
                break;
            }
        }
        Ok(())
    }

    fn pace(&mut self) {
        let Some(interval) = self.options.frame_interval else {
            return;
        };
        self.next_frame += interval;
        let now = Instant::now();
        if self.next_frame > now {
            std::thread::sleep((self.next_frame - now).min(Duration::from_millis(8)));
        } else {
            self.next_frame = now;
        }
    }

    fn sample(&mut self, force: bool) {
        let now = Instant::now();
        if !force && now.duration_since(self.last_sample) < self.options.sample_every {
            return;
        }
        let window = now.duration_since(self.last_sample).as_secs_f64().max(1e-3);
        let frames = self.window_stats.frames();
        let mut sample = Sample {
            elapsed_s: now.duration_since(self.started).as_secs_f64(),
            scenario: self.current.name.clone(),
            iter: self.current.iters,
            frames,
            fps: frames as f64 / window,
            tick_p50_ms: self.window_stats.tick_ms(50.0),
            tick_p95_ms: self.window_stats.tick_ms(95.0),
            tick_p99_ms: self.window_stats.tick_ms(99.0),
            present_p50_ms: self.window_stats.present_ms(50.0),
            present_p95_ms: self.window_stats.present_ms(95.0),
            present_p99_ms: self.window_stats.present_ms(99.0),
            frame_p50_ms: self.window_stats.frame_ms(50.0),
            frame_p95_ms: self.window_stats.frame_ms(95.0),
            frame_p99_ms: self.window_stats.frame_ms(99.0),
            lines: self.lines,
            ..Sample::default()
        };
        sample.swapchain_bytes = self.presenter.swapchain_bytes();
        sample.fill(
            &self.engine,
            &self.errors,
            self.present_errors,
            self.script_errors_total,
        );
        self.push_row(sample);
        self.window_stats.clear();
        self.last_sample = now;
    }

    fn push_row(&mut self, sample: Sample) {
        if let Some(csv) = self.csv.as_mut() {
            let line = sample
                .columns()
                .into_iter()
                .map(|(_, value)| value)
                .collect::<Vec<_>>()
                .join(",");
            if writeln!(csv, "{line}").is_ok() {
                let _ = csv.flush();
            }
        }
        self.rows.push(sample);
    }

    pub(crate) fn write_csv_header(&mut self) -> Result<(), String> {
        let Some(csv) = self.csv.as_mut() else {
            return Ok(());
        };
        let header = Sample::default()
            .columns()
            .into_iter()
            .map(|(name, _)| name.to_string())
            .collect::<Vec<_>>()
            .join(",");
        writeln!(csv, "{header}").map_err(|error| format!("write soak.csv: {error}"))?;
        csv.flush().map_err(|error| format!("flush soak.csv: {error}"))
    }

    fn track_script_errors(&mut self) {
        let errors = self.engine.script_errors();
        let current = errors.len() as u64;
        if current < self.script_errors_seen {
            self.script_errors_seen = 0;
        }
        if current > self.script_errors_seen {
            let added = current - self.script_errors_seen;
            self.script_errors_total += added;
            if self.failures.len() < 40 {
                for error in &errors[(self.script_errors_seen as usize).min(errors.len())..] {
                    self.failures.push(format!("script error: {error}"));
                }
            }
        }
        self.script_errors_seen = current;
    }

    fn answer_dialogs(&mut self) {
        while let Some(request) = self.engine.pending_dialogs().first().cloned() {
            let text = request.requires_text().then_some(b"player" as &[u8]);
            let button = request.default_button.clamp(1, request.buttons.count());
            if self.engine.answer_dialog(request.id, button, text).is_err() {
                break;
            }
        }
    }

    fn observe_text(&mut self) {
        let now = Instant::now();
        if let Some(hash) = self.text_ops_hash() {
            if self.pending_hash == Some(hash) {
                self.quiet_frames += 1;
            } else {
                self.pending_hash = Some(hash);
                self.pending_last_op = now;
                self.quiet_frames = 0;
            }
        } else if self.pending_hash.is_some() {
            self.quiet_frames += 1;
        } else {
            return;
        }
        if self.quiet_frames < TEXT_STABLE_FRAMES {
            return;
        }
        let settled = self.pending_hash.take();
        self.quiet_frames = 0;
        if settled.is_some_and(|hash| Some(hash) != self.line_hash) {
            self.line_hash = settled;
            self.lines += 1;
            if let Some(advance) = self.last_advance {
                let latency = self.pending_last_op.saturating_duration_since(advance);
                self.current.line_latency_ms.push(latency.as_secs_f64() * 1000.0);
            }
        }
        self.last_advance = None;
    }

    fn text_ops_hash(&self) -> Option<u64> {
        let state = self.engine.gfx_state()?;
        let commands = state.surfaces.surface_commands();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        let mut any = false;
        for command in &commands {
            let yu_gfx::surface::command::SurfaceOp::Text(draw) = &command.op else {
                continue;
            };
            let id = command.target.layer.display();
            let counted = match self.text_scope {
                TextScope::Message => id.contains("MESW"),
                TextScope::All => !id.starts_with("ES.MENU") && !id.starts_with("ES.CONFIG"),
            };
            if counted {
                draw.bytes.hash(&mut hasher);
                any = true;
            }
        }
        any.then_some(hasher.finish())
    }

    fn recycle_point(&mut self) -> RecyclePoint {
        let mut sample = Sample {
            swapchain_bytes: self.presenter.swapchain_bytes(),
            ..Default::default()
        };
        sample.fill(
            &self.engine,
            &self.errors,
            self.present_errors,
            self.script_errors_total,
        );
        RecyclePoint {
            iter: self.current.iters,
            metal_bytes: sample.metal_bytes,
            footprint_bytes: sample.footprint_bytes,
            gpu_total: sample.gpu_total,
            gpu_cached_bytes: sample.gpu_cached_bytes,
            rss_bytes: sample.rss_bytes,
        }
    }

    fn rng_next(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }

    fn base(&self) -> Option<ScreenKind> {
        self.engine.ui_screen_state().map(|state| state.base())
    }

    fn overlay(&self) -> Option<ScreenKind> {
        self.engine.ui_screen_state().and_then(|state| state.overlay())
    }

    fn visible(&self, key: &str) -> usize {
        self.engine.last_frame().map_or(0, |frame| {
            frame
                .layers
                .iter()
                .filter(|layer| layer.visible && layer.alpha > 0 && layer.id.display().contains(key))
                .count()
        })
    }

    fn find_layer(&self, parts: &[&str]) -> Option<String> {
        let frame = self.engine.last_frame()?;
        frame
            .layers
            .iter()
            .filter(|layer| layer.visible && layer.alpha > 0)
            .map(|layer| layer.id.display())
            .filter(|id| parts.iter().all(|part| id.contains(part)))
            .min_by_key(String::len)
    }

    fn click(&mut self, x: i64, y: i64, wait: u32) -> Result<(), String> {
        self.engine.set_cursor(x, y);
        self.steps(2)?;
        self.engine.set_input("MOUSE_L", true);
        self.steps(1)?;
        self.engine.set_input("MOUSE_L", false);
        self.steps(wait)
    }

    fn pulse(&mut self, key: &str, wait: u32) -> Result<(), String> {
        self.engine.pulse_input(key);
        self.steps(wait)
    }

    fn hold(&mut self, key: &str, pressed: bool) {
        self.engine.set_input(key, pressed);
    }

    fn btn(&mut self, label: &[u8], wait: u32) -> Result<bool, String> {
        let mut on = label.to_vec();
        on.extend_from_slice(b".ON");
        let hit = yu_host::button::trigger_game_button(&mut self.engine, label)
            || self.engine.call_task_at_label("es.IDBtnTask", &on).unwrap_or(false);
        self.steps(wait)?;
        Ok(hit)
    }

    fn close_overlays(&mut self) -> Result<(), String> {
        for _ in 0..12 {
            let Some(kind) = self.overlay() else {
                return Ok(());
            };
            let before = self.overlay();
            match kind {
                ScreenKind::Menu => {
                    self.btn(b"ES.MENU.BTN.BACK", 40)?;
                }
                ScreenKind::Config => {
                    self.btn(b"ES.CONFIG.BTN.BACK", 40)?;
                }
                ScreenKind::FontSelect => {
                    self.btn(b"ES.CONFIGSELFONT.FONT.CLOSE", 40)?;
                }
                ScreenKind::Save => {
                    self.btn(b"ES.SAVE.BTN.BACK", 40)?;
                }
                ScreenKind::Load => {
                    self.btn(b"ES.LOAD.BTN.BACK", 40)?;
                }
                ScreenKind::QuickSave => {
                    self.btn(b"ES.QSAVE.BTN.NO", 40)?;
                }
                ScreenKind::QuickLoad => {
                    self.btn(b"ES.QLOADCONF.BTN.NO", 40)?;
                }
                ScreenKind::PrevSelect => {
                    self.btn(b"ES.PREVSELCONF.BTN.NO", 40)?;
                }
                ScreenKind::Log => {
                    self.pulse("KEY_BS", 40)?;
                }
                ScreenKind::TitleConfirm | ScreenKind::EndConfirm => {
                    if let Some(no) = self.find_layer(&["CONF", ".BTN.NO"]) {
                        self.btn(no.as_bytes(), 40)?;
                    } else {
                        self.pulse("MOUSE_R", 40)?;
                    }
                }
                ScreenKind::Title | ScreenKind::GameMain => return Ok(()),
            }
            if self.overlay() == before {
                self.pulse("MOUSE_R", 40)?;
            }
        }
        if self.overlay().is_some() {
            Err("overlays never closed".to_string())
        } else {
            Ok(())
        }
    }

    fn restart_engine(&mut self) -> Result<(), String> {
        self.hold("KEY_CTRL", false);
        self.engine
            .restart()
            .map_err(|error| format!("engine restart failed: {error}"))?;
        self.options.budgets.apply(&mut self.engine);
        self.presenter.reset_bindings();
        self.line_hash = None;
        self.pending_hash = None;
        self.quiet_frames = 0;
        self.last_advance = None;
        self.script_errors_seen = 0;
        self.story_entered = false;
        self.steps(240)?;
        Ok(())
    }

    fn ensure_story(&mut self) -> Result<(), String> {
        if self.engine.lifecycle().is_terminal() {
            self.restart_engine()?;
        }
        self.close_overlays()?;
        if self.base().is_none() {
            self.steps(600)?;
        }
        if !self.story_entered && self.base() == Some(ScreenKind::GameMain) {
            self.skip_demo()?;
        }
        if self.base() == Some(ScreenKind::Title) {
            self.enter_story()?;
            self.story_entered = true;
        }
        self.clear_choices()?;
        if self.base() == Some(ScreenKind::GameMain) {
            return Ok(());
        }
        self.close_overlays()?;
        if self.base() == Some(ScreenKind::GameMain) {
            return Ok(());
        }
        Err(format!(
            "story unavailable (base={:?} overlay={:?})",
            self.base(),
            self.overlay()
        ))
    }

    fn skip_demo(&mut self) -> Result<(), String> {
        for _ in 0..40 {
            if self.timed_out || self.base() != Some(ScreenKind::GameMain) {
                break;
            }
            self.click(START_X, START_Y, 12)?;
        }
        self.steps(120)?;
        Ok(())
    }

    fn enter_story(&mut self) -> Result<(), String> {
        if self.base() == Some(ScreenKind::GameMain) && self.overlay().is_none() {
            return Ok(());
        }
        for _ in 0..90 {
            if self.timed_out {
                break;
            }
            if self.base() == Some(ScreenKind::GameMain) && self.overlay().is_none() {
                self.steps(60)?;
                return Ok(());
            }
            if self.visible("ES.TITLE.") == 0 && self.base().is_some_and(|b| b != ScreenKind::Title) {
                self.close_overlays()?;
                self.steps(60)?;
                if self.base() == Some(ScreenKind::GameMain) {
                    return Ok(());
                }
            }
            self.click(START_X, START_Y, 12)?;
        }
        if self.base() == Some(ScreenKind::GameMain) {
            Ok(())
        } else {
            Err(format!(
                "story did not open (base={:?} overlay={:?})",
                self.base(),
                self.overlay()
            ))
        }
    }

    fn ensure_title(&mut self) -> Result<(), String> {
        if self.base() == Some(ScreenKind::Title) {
            return Ok(());
        }
        self.return_to_title().map(|_| ())
    }

    fn return_to_title(&mut self) -> Result<bool, String> {
        if self.base() == Some(ScreenKind::GameMain) {
            self.close_overlays()?;
            self.advance_lines(5)?;
        }
        for attempt in 0..8 {
            if self.base() == Some(ScreenKind::Title) {
                self.story_entered = false;
                return Ok(false);
            }
            if self.engine.lifecycle().is_terminal() {
                break;
            }
            self.close_overlays()?;
            self.advance_lines(2)?;
            self.key_press("KEY_T", 60)?;
            if self.overlay().is_some() {
                self.confirm_dialog()?;
            } else if attempt % 2 == 1 {
                self.title_through_menu()?;
            }
            self.steps(120)?;
            if self.base() == Some(ScreenKind::Title) {
                self.story_entered = false;
                return Ok(false);
            }
        }
        if matches!(self.engine.lifecycle(), Lifecycle::Exited { restart: true })
            || self.base() != Some(ScreenKind::Title)
        {
            self.restart_engine()?;
            self.steps(240)?;
        }
        if self.base() == Some(ScreenKind::Title) {
            Ok(true)
        } else {
            Err(format!(
                "title unreachable (base={:?} overlay={:?})",
                self.base(),
                self.overlay()
            ))
        }
    }

    fn title_through_menu(&mut self) -> Result<(), String> {
        self.btn(b"ES.GAMEMAIN.BTN.MENU", 60)?;
        let title = self
            .visible_buttons()
            .into_iter()
            .find(|id| id.contains("TITLE") && !id.contains("TITLECONF"))
            .and_then(|id| button_name(&id));
        let Some(title) = title else {
            self.close_overlays()?;
            return Ok(());
        };
        self.btn(title.as_bytes(), 120)?;
        if self.overlay().is_some() {
            self.confirm_dialog()?;
        }
        Ok(())
    }

    fn confirm_dialog(&mut self) -> Result<(), String> {
        if self.btn(b"ES.TITLECONF.BTN.YES", 120)? {
            return Ok(());
        }
        let buttons = self.visible_buttons();
        let yes = buttons
            .iter()
            .filter(|id| id.contains("CONF"))
            .find_map(|id| button_name(id).filter(|name| name.ends_with("BTN.YES") || name.ends_with("BTN.OK")))
            .or_else(|| {
                buttons
                    .iter()
                    .find_map(|id| button_name(id).filter(|name| name.ends_with("BTN.YES")))
            });
        if let Some(yes) = yes {
            self.btn(yes.as_bytes(), 120).map(|_| ())
        } else {
            eprintln!("[soak] confirm dialog buttons: {buttons:?}");
            self.key_press("KEY_ENTER", 120)
        }
    }

    fn clear_choices(&mut self) -> Result<(), String> {
        for _ in 0..3 {
            if self.timed_out || self.choice_buttons().is_empty() {
                break;
            }
            self.pick_first_choice()?;
        }
        Ok(())
    }

    fn pick_first_choice(&mut self) -> Result<bool, String> {
        let candidates = self.choice_buttons();
        if candidates.is_empty() {
            return Ok(false);
        }
        eprintln!(
            "[soak] choice appeared after {} lines; buttons: {candidates:?}",
            self.lines
        );
        let Some((_, x, y)) = candidates.into_iter().min_by_key(|(_, x, y)| (*y, *x)) else {
            return Ok(false);
        };
        self.click(x, y, 60)?;
        Ok(true)
    }

    fn choice_buttons(&self) -> Vec<(String, i64, i64)> {
        let Some(frame) = self.engine.last_frame() else {
            return Vec::new();
        };
        let Some(gfx) = self.engine.gfx_state() else {
            return Vec::new();
        };
        frame
            .layers
            .iter()
            .filter(|layer| layer.visible && layer.alpha > 0 && layer.status == yu_gfx::LayerStatus::Executable)
            .filter_map(|layer| {
                let id = layer.id.display();
                if !id.contains("SEL.BTN.") {
                    return None;
                }
                let size = layer.image_size().or_else(|| match &layer.texture {
                    yu_gfx::TextureRef::Asset(key) => gfx.assets.asset_size(key),
                    _ => None,
                })?;
                let (sx, sy) = layer.affine_scale();
                let center = (
                    layer.transform.x + f64::from(size.width) * sx / 2.0,
                    layer.transform.y + f64::from(size.height) * sy / 2.0,
                );
                Some((id, center.0.round() as i64, center.1.round() as i64))
            })
            .collect()
    }

    fn visible_buttons(&self) -> Vec<String> {
        self.engine.last_frame().map_or_else(Vec::new, |frame| {
            frame
                .layers
                .iter()
                .filter(|layer| layer.visible && layer.alpha > 0 && layer.id.display().contains(".BTN."))
                .map(|layer| layer.id.display())
                .collect()
        })
    }

    fn key_press(&mut self, key: &str, wait: u32) -> Result<(), String> {
        self.engine.set_input(key, true);
        self.steps(2)?;
        self.engine.set_input(key, false);
        self.steps(wait)
    }

    fn advance_lines(&mut self, count: u32) -> Result<(), String> {
        for _ in 0..count {
            if !self.choice_buttons().is_empty() {
                self.pick_first_choice()?;
                continue;
            }
            self.last_advance = Some(Instant::now());
            self.click(CLICK_X, CLICK_Y, 20)?;
            if !self.choice_buttons().is_empty() {
                self.pick_first_choice()?;
            }
        }
        Ok(())
    }

    fn scenario_dialogue(&mut self, tier: &Tier) -> Result<(), String> {
        self.ensure_story()?;
        let target = u64::from(tier.dialogue_lines);
        let mut idle = 0u32;
        let mut seen = self.lines;
        let mut progress_frame = self.current.frames;
        let mut choices = 0;
        while self.lines < target && !self.timed_out {
            if self.engine.lifecycle().is_terminal() {
                self.restart_engine()?;
                self.ensure_story()?;
                continue;
            }
            if self.base() != Some(ScreenKind::GameMain) || self.overlay().is_some() {
                self.ensure_story()?;
                continue;
            }
            if !self.choice_buttons().is_empty() {
                self.pick_first_choice()?;
                continue;
            }
            self.advance_lines(1)?;
            idle += 23;
            if self.lines == 0 && idle >= 900 {
                self.text_scope = TextScope::All;
                idle = 0;
            }
            if self.lines > 0 {
                idle = 0;
            }
            if self.lines > seen {
                seen = self.lines;
                progress_frame = self.current.frames;
                choices = 0;
            } else if self.lines > 0 && self.current.frames.saturating_sub(progress_frame) >= STALL_FRAMES {
                if choices < MAX_CHOICES && self.pick_first_choice()? {
                    choices += 1;
                    progress_frame = self.current.frames;
                    continue;
                }
                self.current.note = Some(format!(
                    "story stopped advancing after {} lines and {} choice pick(s); scenario ended early",
                    self.lines, choices
                ));
                break;
            }
        }
        Ok(())
    }

    fn scenario_skip(&mut self, tier: &Tier) -> Result<(), String> {
        self.ensure_story()?;
        let deadline = Instant::now() + tier.skip;
        self.hold("KEY_CTRL", true);
        while Instant::now() < deadline && !self.timed_out {
            if self.engine.lifecycle().is_terminal() {
                self.hold("KEY_CTRL", false);
                self.restart_engine()?;
                self.ensure_story()?;
                self.hold("KEY_CTRL", true);
                self.current.iters += 1;
            }
            if self.overlay().is_some() {
                self.hold("KEY_CTRL", false);
                self.close_overlays()?;
                self.hold("KEY_CTRL", true);
            }
            if !self.choice_buttons().is_empty() {
                self.hold("KEY_CTRL", false);
                self.pick_first_choice()?;
                self.hold("KEY_CTRL", true);
            }
            for _ in 0..4 {
                self.steps(15)?;
            }
        }
        self.hold("KEY_CTRL", false);
        self.steps(30)
    }

    fn scenario_config(&mut self, tier: &Tier) -> Result<(), String> {
        self.ensure_story()?;
        let mut stuck = 0u32;
        while self.current.iters < tier.config_toggles && !self.timed_out {
            let opened = self.btn(b"ES.GAMEMAIN.BTN.MENU", 60)?;
            if !opened || self.overlay() != Some(ScreenKind::Menu) {
                stuck += 1;
                self.ensure_story()?;
                if stuck > MAX_STUCK_ROUNDS {
                    return Err("system menu never opened".to_string());
                }
                continue;
            }
            self.btn(b"ES.MENU.BTN.CONFIG", 90)?;
            if self.overlay() == Some(ScreenKind::Config) {
                for (x, y) in TABS {
                    self.click(x, y, 30)?;
                }
                self.btn(b"ES.CONFIG.BTN.BACK", 60)?;
            }
            if self.overlay() == Some(ScreenKind::Menu) {
                self.btn(b"ES.MENU.BTN.BACK", 60)?;
            }
            self.close_overlays()?;
            let point = self.recycle_point();
            self.current.recycle_points.push(point);
            self.current.iters += 1;
        }
        Ok(())
    }

    fn scenario_saveload(&mut self, tier: &Tier) -> Result<(), String> {
        self.ensure_story()?;
        let mut stuck = 0u32;
        while self.current.iters < tier.saveload_cycles && !self.timed_out {
            self.btn(b"ES.GAMEMAIN.BTN.QSAVE", 60)?;
            if self.overlay() == Some(ScreenKind::QuickSave) {
                self.btn(b"ES.QSAVE.BTN.YES", 120)?;
            }
            self.close_overlays()?;
            self.advance_lines(3)?;
            self.btn(b"ES.GAMEMAIN.BTN.QLOAD", 60)?;
            if self.overlay() == Some(ScreenKind::QuickLoad) {
                self.btn(b"ES.QLOADCONF.BTN.YES", 150)?;
            }
            self.close_overlays()?;
            if self.base() != Some(ScreenKind::GameMain) {
                stuck += 1;
                self.ensure_story()?;
                if stuck > MAX_STUCK_ROUNDS {
                    return Err("quick save/load never completed".to_string());
                }
                continue;
            }
            let point = self.recycle_point();
            self.current.recycle_points.push(point);
            self.current.iters += 1;
        }
        Ok(())
    }

    fn scenario_backlog(&mut self, tier: &Tier) -> Result<(), String> {
        self.ensure_story()?;
        self.advance_lines(5)?;
        while self.current.iters < tier.backlog_toggles && !self.timed_out {
            self.pulse("KEY_BS", 60)?;
            self.pulse("KEY_BS", 40)?;
            if self.overlay().is_some() || self.visible("ES.LOG") > 0 {
                self.close_overlays()?;
            }
            let point = self.recycle_point();
            self.current.recycle_points.push(point);
            self.current.iters += 1;
        }
        Ok(())
    }

    fn scenario_cgmode(&mut self, tier: &Tier) -> Result<(), String> {
        self.ensure_story()?;
        let mut stuck = 0u32;
        while self.current.iters < tier.cg_cycles && !self.timed_out {
            self.btn(b"ES.GAMEMAIN.BTN.CGMODE", 90)?;
            if self.visible("ES.CGMODE.") == 0 {
                stuck += 1;
                self.close_overlays()?;
                self.ensure_story()?;
                if stuck > MAX_STUCK_ROUNDS {
                    return Err("cg mode never opened".to_string());
                }
                continue;
            }
            self.click(130, 190, 90)?;
            self.pulse("MOUSE_R", 60)?;
            self.btn(b"ES.CGMODE.BTN.BACK", 90)?;
            self.close_overlays()?;
            let point = self.recycle_point();
            self.current.recycle_points.push(point);
            self.current.iters += 1;
        }
        Ok(())
    }

    fn scenario_movie(&mut self, tier: &Tier) -> Result<(), String> {
        self.steps(300)?;
        if self.ensure_title().is_err() {
            self.current.note = Some(
                "title reached through the host-level engine restart after the in-game shortcut was ignored"
                    .to_string(),
            );
            self.restart_engine()?;
            self.steps(300)?;
        }
        let Some(entry) = self.movie_entry() else {
            self.current.note = Some("no movie entry button found on the title screen".to_string());
            return Ok(());
        };
        while self.current.iters < tier.movie_plays && !self.timed_out {
            self.btn(entry.as_bytes(), 120)?;
            let deadline = Instant::now() + Duration::from_secs(120);
            while self.base() != Some(ScreenKind::Title) && Instant::now() < deadline && !self.timed_out {
                self.steps(60)?;
            }
            if self.base() != Some(ScreenKind::Title) {
                self.key_press("KEY_ESC", 120)?;
                self.ensure_title()?;
            }
            self.steps(120)?;
            self.current.iters += 1;
        }
        Ok(())
    }

    fn movie_entry(&self) -> Option<String> {
        let frame = self.engine.last_frame()?;
        frame
            .layers
            .iter()
            .filter(|layer| layer.visible && layer.alpha > 0)
            .map(|layer| layer.id.display())
            .filter(|id| {
                id.starts_with("ES.TITLE.BTN.")
                    && !id.contains("START")
                    && !id.contains("CONFIG")
                    && ["OP", "MOVIE", "OPEN", "ED"].iter().any(|needle| id.contains(needle))
            })
            .min_by_key(String::len)
    }

    fn scenario_title(&mut self, tier: &Tier) -> Result<(), String> {
        self.ensure_story()?;
        self.advance_lines(5)?;
        while self.current.iters < tier.title_returns && !self.timed_out {
            let restarted = self.return_to_title()?;
            if restarted {
                self.current.note = Some("reached the title through the host-level engine restart".to_string());
            }
            self.steps(120)?;
            self.enter_story()?;
            self.steps(120)?;
            let point = self.recycle_point();
            self.current.recycle_points.push(point);
            eprintln!(
                "[soak] title cycle {} metal={} MiB footprint={} MiB gpu={} MiB",
                self.current.iters,
                point.metal_bytes / 1_048_576,
                point.footprint_bytes / 1_048_576,
                point.gpu_total / 1_048_576
            );
            self.advance_lines(5)?;
            self.current.iters += 1;
        }
        Ok(())
    }

    fn scenario_lifecycle(&mut self, tier: &Tier) -> Result<(), String> {
        self.ensure_story()?;
        while self.current.iters < tier.lifecycle_cycles && !self.timed_out {
            let cycle = self.current.iters % 3;
            match cycle {
                0 => {
                    self.restart_engine()?;
                    self.ensure_story()?;
                    self.current.note = Some("engine restart".to_string());
                }
                1 => {
                    self.engine.set_host_suspended(true);
                    std::thread::sleep(Duration::from_millis(500));
                    self.engine.set_host_suspended(false);
                    self.steps(180)?;
                    self.current.note = Some("suspend and resume".to_string());
                }
                _ => {
                    self.window.set_client_size(1024, 576);
                    self.steps(120)?;
                    self.window.reset_to_default_size();
                    self.steps(120)?;
                    self.current.note = Some("window resize".to_string());
                }
            }
            self.advance_lines(3)?;
            let point = self.recycle_point();
            self.current.recycle_points.push(point);
            eprintln!(
                "[soak] lifecycle cycle {} ({cycle}) metal={} MiB footprint={} MiB gpu={} MiB",
                self.current.iters,
                point.metal_bytes / 1_048_576,
                point.footprint_bytes / 1_048_576,
                point.gpu_total / 1_048_576
            );
            self.current.iters += 1;
        }
        self.current.note = None;
        Ok(())
    }

    fn scenario_mixed(&mut self, tier: &Tier) -> Result<(), String> {
        self.ensure_story()?;
        let deadline = Instant::now() + tier.mixed;
        let mut since_title = 0u32;
        while Instant::now() < deadline && !self.timed_out {
            if self.engine.lifecycle().is_terminal() {
                self.restart_engine()?;
            }
            if self.base() != Some(ScreenKind::GameMain) {
                self.ensure_story()?;
            }
            since_title += 1;
            if since_title >= 16 {
                since_title = 0;
                if self.return_to_title().is_ok() {
                    self.enter_story()?;
                    self.steps(120)?;
                    let point = self.recycle_point();
                    self.current.recycle_points.push(point);
                }
            } else {
                match self.rng_next() % 8 {
                    0 => self.advance_lines(10)?,
                    1 => {
                        self.pulse("KEY_BS", 60)?;
                        self.close_overlays()?;
                    }
                    2 => {
                        self.btn(b"ES.GAMEMAIN.BTN.MENU", 60)?;
                        self.btn(b"ES.MENU.BTN.BACK", 60)?;
                        self.close_overlays()?;
                    }
                    3 => {
                        self.btn(b"ES.GAMEMAIN.BTN.QSAVE", 60)?;
                        self.btn(b"ES.QSAVE.BTN.YES", 90)?;
                        self.close_overlays()?;
                    }
                    4 => {
                        self.btn(b"ES.GAMEMAIN.BTN.QLOAD", 60)?;
                        self.btn(b"ES.QLOADCONF.BTN.YES", 120)?;
                        self.close_overlays()?;
                    }
                    5 => {
                        self.btn(b"ES.GAMEMAIN.BTN.CGMODE", 90)?;
                        self.click(130, 190, 60)?;
                        self.btn(b"ES.CGMODE.BTN.BACK", 60)?;
                        self.close_overlays()?;
                    }
                    6 => {
                        self.btn(b"ES.GAMEMAIN.BTN.MENU", 60)?;
                        self.btn(b"ES.MENU.BTN.CONFIG", 90)?;
                        for (x, y) in TABS {
                            self.click(x, y, 20)?;
                        }
                        self.btn(b"ES.CONFIG.BTN.BACK", 60)?;
                        self.btn(b"ES.MENU.BTN.BACK", 60)?;
                        self.close_overlays()?;
                    }
                    _ => {
                        self.hold("KEY_CTRL", true);
                        self.steps(300)?;
                        self.hold("KEY_CTRL", false);
                        self.close_overlays()?;
                    }
                }
            }
            self.current.iters += 1;
        }
        Ok(())
    }

    pub(crate) fn warmup(&mut self) -> Result<(), String> {
        self.begin_scenario("warmup");
        self.steps(600)?;
        if let Err(error) = self.warmup_body() {
            eprintln!("[soak] warmup incomplete: {error}");
            self.failures.push(format!("warmup: {error}"));
            self.current.note = Some(error);
            if self.engine.lifecycle().is_terminal() {
                self.restart_engine()?;
            }
        }
        self.end_scenario();
        Ok(())
    }

    fn warmup_body(&mut self) -> Result<(), String> {
        self.ensure_story()?;
        self.advance_lines(12)?;
        self.btn(b"ES.GAMEMAIN.BTN.MENU", 60)?;
        self.btn(b"ES.MENU.BTN.CONFIG", 90)?;
        for (x, y) in TABS {
            self.click(x, y, 20)?;
        }
        self.btn(b"ES.CONFIG.BTN.BACK", 60)?;
        self.close_overlays()?;
        self.pulse("KEY_BS", 60)?;
        self.close_overlays()?;
        self.advance_lines(6)
    }
}
