use std::fs;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use euphoria_macos::process;
use objc2_metal::MTLDevice;
use yu_engine::engine::Engine;
use yu_gfx::HoldKind;

use crate::stats;

pub(crate) type ErrorLog = Arc<Mutex<Vec<String>>>;

pub(crate) fn error_log() -> ErrorLog {
    Arc::new(Mutex::new(Vec::new()))
}

pub(crate) fn metal_allocated_bytes() -> Option<u64> {
    let devices = objc2_metal::MTLCopyAllDevices();
    if devices.is_empty() {
        return None;
    }
    let mut total = 0u64;
    for device in devices.iter() {
        total += device.currentAllocatedSize() as u64;
    }
    Some(total)
}

pub(crate) fn open_descriptors() -> Option<u64> {
    let count = fs::read_dir("/dev/fd").ok()?.count() as u64;
    Some(count.saturating_sub(1))
}

pub(crate) struct WindowStats {
    tick: Vec<f64>,
    present: Vec<f64>,
    total: u64,
}

impl WindowStats {
    pub(crate) fn new() -> Self {
        Self {
            tick: Vec::new(),
            present: Vec::new(),
            total: 0,
        }
    }

    pub(crate) fn push(&mut self, tick: Duration, present: Duration) {
        if self.tick.len() < 8192 {
            self.tick.push(tick.as_secs_f64() * 1000.0);
            self.present.push(present.as_secs_f64() * 1000.0);
        }
        self.total += 1;
    }

    pub(crate) fn frames(&self) -> u64 {
        self.total
    }

    pub(crate) fn tick_ms(&self, percent: f64) -> f64 {
        stats::percentile(&self.tick, percent)
    }

    pub(crate) fn present_ms(&self, percent: f64) -> f64 {
        stats::percentile(&self.present, percent)
    }

    pub(crate) fn frame_ms(&self, percent: f64) -> f64 {
        let frames: Vec<f64> = self.tick.iter().zip(&self.present).map(|(t, p)| t + p).collect();
        stats::percentile(&frames, percent)
    }

    pub(crate) fn clear(&mut self) {
        self.tick.clear();
        self.present.clear();
        self.total = 0;
    }
}

fn site_label(file: &str) -> String {
    let file = file.strip_prefix("crates/").unwrap_or(file);
    let (crate_name, path) = file.split_once('/').unwrap_or(("", file));
    format!("{crate_name}/{path}")
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Sample {
    pub(crate) elapsed_s: f64,
    pub(crate) scenario: String,
    pub(crate) iter: u32,
    pub(crate) engine_frame: u64,
    pub(crate) frames: u64,
    pub(crate) fps: f64,
    pub(crate) tick_p50_ms: f64,
    pub(crate) tick_p95_ms: f64,
    pub(crate) tick_p99_ms: f64,
    pub(crate) present_p50_ms: f64,
    pub(crate) present_p95_ms: f64,
    pub(crate) present_p99_ms: f64,
    pub(crate) frame_p50_ms: f64,
    pub(crate) frame_p95_ms: f64,
    pub(crate) frame_p99_ms: f64,
    pub(crate) rss_bytes: u64,
    pub(crate) footprint_bytes: u64,
    pub(crate) virtual_bytes: u64,
    pub(crate) compressed_bytes: u64,
    pub(crate) threads: u64,
    pub(crate) fds: u64,
    pub(crate) metal_bytes: u64,
    pub(crate) gpu_total: usize,
    pub(crate) gpu_targets: usize,
    pub(crate) gpu_surfaces: usize,
    pub(crate) gpu_textures: usize,
    pub(crate) gpu_sink: usize,

    pub(crate) gpu_sink_textures: usize,

    pub(crate) gpu_sink_targets: usize,

    pub(crate) gpu_sink_exact: usize,

    pub(crate) gpu_sink_inputs: usize,

    pub(crate) gpu_sink_produced: usize,
    pub(crate) gpu_readback: usize,
    pub(crate) gpu_text: usize,
    pub(crate) gpu_vertices: usize,
    pub(crate) gpu_cap: usize,

    pub(crate) gpu_unaccounted: usize,

    pub(crate) texture_store_bytes: usize,

    pub(crate) texture_store_budget: usize,

    pub(crate) swapchain_bytes: u64,

    pub(crate) malloc_live_bytes: usize,

    pub(crate) cpu_texture_prefetch: usize,

    pub(crate) cpu_text_bases: usize,

    pub(crate) cpu_glyph_sheets: usize,

    pub(crate) cpu_fonts: usize,

    pub(crate) cpu_movie_bytes: usize,

    pub(crate) cpu_sound_bytes: usize,

    pub(crate) gfx_cpu_pixel_budget: usize,

    pub(crate) pixel_textures: usize,

    pub(crate) pixel_bytes: usize,

    pub(crate) pixel_holders: String,

    pub(crate) gfx_installed_bytes: usize,

    pub(crate) gfx_pinned_bytes: usize,

    pub(crate) gfx_resident_layers: usize,
    pub(crate) pipelines: usize,
    pub(crate) bind_groups: usize,
    pub(crate) pipelines_created: u64,
    pub(crate) bind_groups_created: u64,
    pub(crate) gpu_texture_count: usize,
    pub(crate) snapshots: usize,
    pub(crate) hal_textures: usize,

    pub(crate) hal_views: usize,

    pub(crate) hal_buffers: usize,

    pub(crate) hal_bind_groups: usize,

    pub(crate) hal_encoders: usize,

    pub(crate) queue_pending: usize,

    pub(crate) queue_peak_pending: usize,

    pub(crate) queue_max_lag_us: u64,

    pub(crate) queue_waits: u64,

    pub(crate) queue_wait_us: u64,

    pub(crate) registry_textures: usize,

    pub(crate) registry_bytes: usize,

    pub(crate) parked_textures: usize,

    pub(crate) parked_bytes: usize,

    pub(crate) idle_pool: usize,

    pub(crate) idle_pool_bytes: usize,

    pub(crate) gpu_pixel_textures: usize,

    pub(crate) gpu_pixel_bytes: usize,

    pub(crate) gpu_pixel_holders: String,

    pub(crate) pixel_kind_cache_bytes: usize,

    pub(crate) pixel_kind_snapshot_bytes: usize,

    pub(crate) pixel_kind_live_bytes: usize,

    pub(crate) pixel_kind_transient_bytes: usize,

    pub(crate) pixel_kind_readback_bytes: usize,

    pub(crate) gpu_cached_bytes: usize,
    pub(crate) gfx_gpu_snapshot_bytes: usize,
    pub(crate) gfx_gpu_snapshot_versions: usize,
    pub(crate) sink_executed: u64,
    pub(crate) sink_submits: u64,
    pub(crate) sink_readpoint_submits: u64,
    pub(crate) sink_readbacks: u64,
    pub(crate) sink_readback_failures: u64,
    pub(crate) sink_retired: u64,
    pub(crate) sink_resident: usize,
    pub(crate) sink_input: usize,
    pub(crate) sink_readback_p50_us: u64,
    pub(crate) sink_readback_p95_us: u64,
    pub(crate) sink_readback_p99_us: u64,
    pub(crate) sink_peak_live_textures: usize,
    pub(crate) sink_held_textures: usize,
    pub(crate) sink_held_bytes: usize,

    pub(crate) sink_checked_out: usize,

    pub(crate) sink_checked_out_held: usize,
    pub(crate) sink_budget: usize,
    pub(crate) sink_text_deferred: u64,
    pub(crate) sink_text_materialized: u64,
    pub(crate) pinned_groups: usize,
    pub(crate) cpu_pixels_bytes: usize,
    pub(crate) report_layers: u32,
    pub(crate) report_visible: u32,
    pub(crate) report_text_draws: usize,
    pub(crate) report_text_glyphs: usize,
    pub(crate) report_skipped: u32,
    pub(crate) report_missing_assets: usize,
    pub(crate) report_diags: usize,
    pub(crate) live_tasks: usize,
    pub(crate) script_errors: u64,
    pub(crate) wgpu_errors: usize,
    pub(crate) present_errors: u64,
    pub(crate) lines: u64,
    pub(crate) base_screen: String,
    pub(crate) overlay_screen: String,
}

impl Sample {
    pub(crate) fn fill(&mut self, engine: &Engine, errors: &ErrorLog, present_errors: u64, script_errors_total: u64) {
        let renderer = engine.wgpu_renderer();
        let memory = renderer.map_or_else(Default::default, |r| r.gpu_memory());
        let counts = renderer.map_or_else(Default::default, |r| r.cache_counts());
        let sink = renderer.and_then(|r| r.surface_sink_stats()).unwrap_or_default();
        let report = engine.last_report();
        let render = engine.render_report();
        let process = process::process_memory().unwrap_or_default();
        let screen = engine.ui_screen_state();
        self.engine_frame = report.frame;
        self.rss_bytes = process.resident_bytes;
        self.footprint_bytes = process.footprint_bytes;
        self.virtual_bytes = process.virtual_bytes;
        self.compressed_bytes = process.compressed_bytes;
        self.malloc_live_bytes = process.malloc_live_bytes;
        self.threads = process::thread_count().unwrap_or(0) as u64;
        self.fds = open_descriptors().unwrap_or(0);
        self.metal_bytes = metal_allocated_bytes().unwrap_or(0);
        self.gpu_total = memory.total;
        self.gpu_targets = memory.targets;
        self.gpu_surfaces = memory.surfaces;
        self.gpu_textures = memory.textures;
        self.gpu_sink = memory.sink;
        self.gpu_sink_textures = memory.sink_textures;
        self.gpu_sink_targets = memory.sink_targets;
        self.gpu_sink_exact = memory.sink_exact;
        self.gpu_sink_inputs = memory.sink_inputs;
        self.gpu_sink_produced = memory.sink_produced;
        self.gpu_readback = memory.readback;
        self.gpu_text = memory.text;
        self.gpu_vertices = memory.vertices;
        self.gpu_cap = renderer.map_or(0, |r| r.gpu_memory_cap());
        self.gpu_unaccounted = self.metal_bytes.saturating_sub(self.gpu_total as u64) as usize;
        self.texture_store_bytes = renderer.map_or(0, |r| r.textures.resident_bytes());
        let cpu = renderer.map_or_else(Default::default, |r| r.cpu_memory());
        self.cpu_texture_prefetch = cpu.texture_prefetch;
        self.cpu_text_bases = (cpu.composed_text + cpu.text_bases) as usize;
        self.cpu_glyph_sheets = cpu.glyph_sheet_blocks;
        self.cpu_fonts = cpu.host_fonts;
        self.cpu_movie_bytes = engine.movie_bytes();
        self.cpu_sound_bytes = engine.sound_bytes();
        self.gfx_cpu_pixel_budget = engine.gfx_state().map_or(0, |state| state.surfaces.cpu_pixel_budget());
        let registry = yu_gfx::pixel_registry();
        self.pixel_textures = registry.textures;
        self.pixel_bytes = registry.bytes;
        self.pixel_kind_cache_bytes = registry.kind_bytes(HoldKind::Cache);
        self.pixel_kind_snapshot_bytes = registry.kind_bytes(HoldKind::Snapshot);
        self.pixel_kind_live_bytes = registry.kind_bytes(HoldKind::LiveSurface);
        self.pixel_kind_transient_bytes = registry.kind_bytes(HoldKind::Transient);
        self.pixel_kind_readback_bytes = registry.kind_bytes(HoldKind::Readback);
        self.pixel_holders = registry
            .holders
            .iter()
            .take(10)
            .map(|holder| format!("{}:{}={}", site_label(holder.file), holder.line, holder.bytes))
            .collect::<Vec<_>>()
            .join(";");
        self.texture_store_budget = renderer.map_or(0, |r| r.textures.budget_bytes());
        if let Some(state) = engine.gfx_state() {
            let stats = state.surfaces.surface_stats();
            self.gfx_installed_bytes = stats.installed_bytes;
            self.gfx_pinned_bytes = stats.pinned_bytes;
            self.gfx_resident_layers = stats.resident_layers;
            self.gfx_gpu_snapshot_bytes = stats.gpu_snapshot_bytes;
            self.gfx_gpu_snapshot_versions = stats.gpu_snapshot_versions;
        }
        self.pipelines = counts.pipelines;
        self.bind_groups = counts.bind_groups;
        self.pipelines_created = counts.pipelines_created;
        self.bind_groups_created = counts.bind_groups_created;
        self.gpu_texture_count = counts.gpu_textures;
        self.snapshots = counts.snapshots;
        self.hal_textures = counts.hal_textures;
        self.hal_views = counts.hal_views;
        self.hal_buffers = counts.hal_buffers;
        self.hal_bind_groups = counts.hal_bind_groups;
        self.hal_encoders = counts.hal_encoders;
        if let Some(renderer) = renderer {
            let flights = renderer.queue_flights();
            self.queue_pending = flights.pending;
            self.queue_peak_pending = flights.peak_pending;
            self.queue_max_lag_us = flights.max_lag_us;
            self.queue_waits = flights.waits;
            self.queue_wait_us = flights.wait_us;
            let census = renderer.texture_census();
            self.registry_textures = census.registry;
            self.registry_bytes = census.registry_bytes;
            self.parked_textures = census.parked;
            self.parked_bytes = census.parked_bytes;
            self.idle_pool = census.idle_pool;
            self.idle_pool_bytes = census.idle_pool_bytes;
            let gpu = yu_render::wgpu::surfaces::gpu_pixel_registry();
            self.gpu_pixel_textures = gpu.textures;
            self.gpu_pixel_bytes = gpu.bytes;
            self.gpu_pixel_holders = gpu
                .holders
                .iter()
                .take(10)
                .map(|holder| format!("{}:{}={}", site_label(holder.file), holder.line, holder.bytes))
                .collect::<Vec<_>>()
                .join(";");
            self.gpu_cached_bytes =
                memory.targets + memory.surfaces + memory.textures + memory.sink + memory.text + memory.text_uploads;
        }
        self.sink_executed = sink.executed;
        self.sink_submits = sink.submits;
        self.sink_readpoint_submits = sink.readpoint_submits;
        self.sink_readbacks = sink.readbacks;
        self.sink_readback_failures = sink.readback_failures;
        self.sink_retired = sink.retired;
        self.sink_resident = sink.resident_bytes;
        self.sink_input = sink.input_bytes;
        self.sink_readback_p50_us = sink.readback_p50_us;
        self.sink_readback_p95_us = sink.readback_p95_us;
        self.sink_readback_p99_us = sink.readback_p99_us;
        self.sink_peak_live_textures = sink.peak_live_textures;
        self.sink_held_textures = sink.held_textures;
        self.sink_held_bytes = sink.held_bytes;
        self.sink_checked_out = sink.checked_out;
        self.sink_checked_out_held = sink.checked_out_held;
        self.sink_budget = renderer.map_or(0, |r| r.gpu_budgets().sink_surfaces);
        self.sink_text_deferred = sink.text_deferred;
        self.sink_text_materialized = sink.text_materialized;
        self.pinned_groups = memory.unaccounted_groups;
        self.cpu_pixels_bytes = engine
            .gfx_state()
            .map_or(0, |state| state.surfaces.surface_stats().cpu_pixels_bytes);
        self.report_layers = report.layers;
        self.report_visible = report.visible;
        self.report_text_draws = render.map_or(0, |r| r.text_draws);
        self.report_text_glyphs = render.map_or(0, |r| r.text_glyphs);
        self.report_skipped = render.map_or(0, |r| r.skipped_ops_total);
        self.report_missing_assets = render.map_or(0, |r| r.missing_assets.len());
        self.report_diags = render.map_or(0, |r| r.diags.len());
        self.live_tasks = engine.live_tasks();
        self.script_errors = script_errors_total;
        self.wgpu_errors = errors.lock().map_or(0, |log| log.len());
        self.present_errors = present_errors;
        self.base_screen = screen.map_or_else(String::new, |s| format!("{:?}", s.base()));
        self.overlay_screen = screen
            .and_then(|s| s.overlay())
            .map_or_else(String::new, |o| format!("{o:?}"));
    }

    pub(crate) fn columns(&self) -> Vec<(&'static str, String)> {
        vec![
            ("elapsed_s", format!("{:.1}", self.elapsed_s)),
            ("scenario", self.scenario.clone()),
            ("iter", self.iter.to_string()),
            ("engine_frame", self.engine_frame.to_string()),
            ("frames", self.frames.to_string()),
            ("fps", format!("{:.1}", self.fps)),
            ("tick_p50_ms", fmt(self.tick_p50_ms)),
            ("tick_p95_ms", fmt(self.tick_p95_ms)),
            ("tick_p99_ms", fmt(self.tick_p99_ms)),
            ("present_p50_ms", fmt(self.present_p50_ms)),
            ("present_p95_ms", fmt(self.present_p95_ms)),
            ("present_p99_ms", fmt(self.present_p99_ms)),
            ("frame_p50_ms", fmt(self.frame_p50_ms)),
            ("frame_p95_ms", fmt(self.frame_p95_ms)),
            ("frame_p99_ms", fmt(self.frame_p99_ms)),
            ("rss_bytes", self.rss_bytes.to_string()),
            ("footprint_bytes", self.footprint_bytes.to_string()),
            ("virtual_bytes", self.virtual_bytes.to_string()),
            ("compressed_bytes", self.compressed_bytes.to_string()),
            ("threads", self.threads.to_string()),
            ("fds", self.fds.to_string()),
            ("metal_bytes", self.metal_bytes.to_string()),
            ("gpu_total", self.gpu_total.to_string()),
            ("gpu_targets", self.gpu_targets.to_string()),
            ("gpu_surfaces", self.gpu_surfaces.to_string()),
            ("gpu_textures", self.gpu_textures.to_string()),
            ("gpu_sink", self.gpu_sink.to_string()),
            ("gpu_sink_textures", self.gpu_sink_textures.to_string()),
            ("gpu_sink_targets", self.gpu_sink_targets.to_string()),
            ("gpu_sink_exact", self.gpu_sink_exact.to_string()),
            ("gpu_sink_inputs", self.gpu_sink_inputs.to_string()),
            ("gpu_sink_produced", self.gpu_sink_produced.to_string()),
            ("gpu_readback", self.gpu_readback.to_string()),
            ("gpu_text", self.gpu_text.to_string()),
            ("gpu_vertices", self.gpu_vertices.to_string()),
            ("gpu_cap", self.gpu_cap.to_string()),
            ("gpu_unaccounted", self.gpu_unaccounted.to_string()),
            ("texture_store_bytes", self.texture_store_bytes.to_string()),
            ("texture_store_budget", self.texture_store_budget.to_string()),
            ("swapchain_bytes", self.swapchain_bytes.to_string()),
            ("malloc_live_bytes", self.malloc_live_bytes.to_string()),
            ("cpu_texture_prefetch", self.cpu_texture_prefetch.to_string()),
            ("cpu_text_bases", self.cpu_text_bases.to_string()),
            ("cpu_glyph_sheets", self.cpu_glyph_sheets.to_string()),
            ("cpu_fonts", self.cpu_fonts.to_string()),
            ("cpu_movie_bytes", self.cpu_movie_bytes.to_string()),
            ("cpu_sound_bytes", self.cpu_sound_bytes.to_string()),
            ("gfx_cpu_pixel_budget", self.gfx_cpu_pixel_budget.to_string()),
            ("pixel_textures", self.pixel_textures.to_string()),
            ("pixel_bytes", self.pixel_bytes.to_string()),
            ("pixel_holders", self.pixel_holders.clone()),
            ("gfx_installed_bytes", self.gfx_installed_bytes.to_string()),
            ("gfx_pinned_bytes", self.gfx_pinned_bytes.to_string()),
            ("gfx_resident_layers", self.gfx_resident_layers.to_string()),
            ("pipelines", self.pipelines.to_string()),
            ("bind_groups", self.bind_groups.to_string()),
            ("pipelines_created", self.pipelines_created.to_string()),
            ("bind_groups_created", self.bind_groups_created.to_string()),
            ("gpu_texture_count", self.gpu_texture_count.to_string()),
            ("snapshots", self.snapshots.to_string()),
            ("hal_textures", self.hal_textures.to_string()),
            ("hal_views", self.hal_views.to_string()),
            ("hal_buffers", self.hal_buffers.to_string()),
            ("hal_bind_groups", self.hal_bind_groups.to_string()),
            ("hal_encoders", self.hal_encoders.to_string()),
            ("queue_pending", self.queue_pending.to_string()),
            ("queue_peak_pending", self.queue_peak_pending.to_string()),
            ("queue_max_lag_us", self.queue_max_lag_us.to_string()),
            ("queue_waits", self.queue_waits.to_string()),
            ("queue_wait_us", self.queue_wait_us.to_string()),
            ("registry_textures", self.registry_textures.to_string()),
            ("registry_bytes", self.registry_bytes.to_string()),
            ("parked_textures", self.parked_textures.to_string()),
            ("parked_bytes", self.parked_bytes.to_string()),
            ("idle_pool", self.idle_pool.to_string()),
            ("idle_pool_bytes", self.idle_pool_bytes.to_string()),
            ("gpu_pixel_textures", self.gpu_pixel_textures.to_string()),
            ("gpu_pixel_bytes", self.gpu_pixel_bytes.to_string()),
            ("gpu_pixel_holders", self.gpu_pixel_holders.clone()),
            ("pixel_kind_cache_bytes", self.pixel_kind_cache_bytes.to_string()),
            ("pixel_kind_snapshot_bytes", self.pixel_kind_snapshot_bytes.to_string()),
            ("pixel_kind_live_bytes", self.pixel_kind_live_bytes.to_string()),
            (
                "pixel_kind_transient_bytes",
                self.pixel_kind_transient_bytes.to_string(),
            ),
            ("pixel_kind_readback_bytes", self.pixel_kind_readback_bytes.to_string()),
            ("gpu_cached_bytes", self.gpu_cached_bytes.to_string()),
            ("gfx_gpu_snapshot_bytes", self.gfx_gpu_snapshot_bytes.to_string()),
            ("gfx_gpu_snapshot_versions", self.gfx_gpu_snapshot_versions.to_string()),
            ("sink_executed", self.sink_executed.to_string()),
            ("sink_submits", self.sink_submits.to_string()),
            ("sink_readpoint_submits", self.sink_readpoint_submits.to_string()),
            ("sink_readbacks", self.sink_readbacks.to_string()),
            ("sink_readback_failures", self.sink_readback_failures.to_string()),
            ("sink_peak_live_textures", self.sink_peak_live_textures.to_string()),
            ("sink_held_textures", self.sink_held_textures.to_string()),
            ("sink_held_bytes", self.sink_held_bytes.to_string()),
            ("sink_checked_out", self.sink_checked_out.to_string()),
            ("sink_checked_out_held", self.sink_checked_out_held.to_string()),
            ("sink_budget", self.sink_budget.to_string()),
            ("sink_text_deferred", self.sink_text_deferred.to_string()),
            ("sink_text_materialized", self.sink_text_materialized.to_string()),
            ("pinned_groups", self.pinned_groups.to_string()),
            ("cpu_pixels_bytes", self.cpu_pixels_bytes.to_string()),
            ("sink_retired", self.sink_retired.to_string()),
            ("sink_resident", self.sink_resident.to_string()),
            ("sink_input", self.sink_input.to_string()),
            ("sink_readback_p50_us", self.sink_readback_p50_us.to_string()),
            ("sink_readback_p95_us", self.sink_readback_p95_us.to_string()),
            ("sink_readback_p99_us", self.sink_readback_p99_us.to_string()),
            ("report_layers", self.report_layers.to_string()),
            ("report_visible", self.report_visible.to_string()),
            ("report_text_draws", self.report_text_draws.to_string()),
            ("report_text_glyphs", self.report_text_glyphs.to_string()),
            ("report_skipped", self.report_skipped.to_string()),
            ("report_missing_assets", self.report_missing_assets.to_string()),
            ("report_diags", self.report_diags.to_string()),
            ("live_tasks", self.live_tasks.to_string()),
            ("script_errors", self.script_errors.to_string()),
            ("wgpu_errors", self.wgpu_errors.to_string()),
            ("present_errors", self.present_errors.to_string()),
            ("lines", self.lines.to_string()),
            ("base_screen", self.base_screen.clone()),
            ("overlay_screen", self.overlay_screen.clone()),
        ]
    }
}

fn fmt(value: f64) -> String {
    format!("{value:.2}")
}
