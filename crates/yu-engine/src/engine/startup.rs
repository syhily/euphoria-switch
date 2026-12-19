mod compat_boot;
mod renderer_init;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashSet;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Instant;

use compat_boot::boot_with_compat;
use renderer_init::init_renderer_and_fonts;
use yu_vm::input::InputTimeline;

use crate::CliResult;
use crate::engine::CompatMode;
use crate::engine::Engine;
use crate::engine::EngineOptions;
use crate::engine::FrameReport;
use crate::engine::apply_patch_font;
use crate::engine::boot::BootBundle;
use crate::engine::clock::RealtimeClock;
use crate::engine::options::connect_command_text;
use crate::engine::trace::frame_digest_env;
use crate::project::Project;
impl Engine {
    pub fn set_render_enabled(&mut self, enabled: bool) {
        self.opts.render = enabled;
    }
    pub fn new(mut project: Project, mut opts: EngineOptions) -> CliResult<Self> {
        let boot_started = Instant::now();
        let (boot_bundle, resolved_compat) = boot_with_compat(&mut project, &mut opts)?;
        let BootBundle {
            mut vm,
            trace,
            state,
            sound,
            save_host,
            viewport,
            probe_order,
            mut capture_bridge,
            identity,
            display,
            patch_font,
            uif,
            font_fallback,
        } = boot_bundle;
        vm.set_data_loose(resolved_compat == CompatMode::Loose);
        if font_fallback {
            opts.tuning.font_fallback = true;
            log::info!(
                target : "yu-font",
                "[patch] non-CP932 patch route: enabling per-glyph missing-glyph fallback"
            );
        }
        if let Some(font) = patch_font.as_ref() {
            apply_patch_font(&mut opts, font)?;
        }
        if opts.tuning.vm_profile {
            vm.set_command_profile(true);
            vm.set_command_profile_sample(1);
            log::warn!(target : "yu-kernel", "[boot] VM opcode profiling ON");
        }
        let boot_ms = boot_started.elapsed().as_secs_f64() * 1000.0;
        let renderer = init_renderer_and_fonts(
            &project,
            &opts,
            boot_ms,
            boot_started,
            probe_order.clone(),
            &state,
            &mut capture_bridge,
            &display,
        )?;
        let command_text = Rc::new(RefCell::new(yu_render::core::TextComposer::new()));
        connect_command_text(&mut state.borrow_mut(), command_text.clone());
        Ok(Self {
            project,
            opts,
            identity,
            uif,
            command_text,
            vm: Some(vm),
            graphics_profile: None,
            state: Some(state),
            text_applied: 0,
            text_page_seq: 0,
            text_layer_seq: Vec::new(),
            sound,
            sound_prewarm: None,
            save_host,
            sound_diags: Vec::new(),
            sound_diags_dropped: 0,
            drained_diags: 0,
            frame_diag_totals: BTreeMap::new(),
            audio: None,
            movie_audio_buf: Vec::new(),
            movie_audio_file: None,
            movie_audio_samples: 0,
            movie_audio_track: false,
            movie_audio_born: false,
            movie_audio_rate_pending: false,
            movie_audio_silent_ticks: 0,
            movie_audio_stats_base: yu_sound::movie::MovieAudioStats::default(),
            movie_audio_silent_warned: false,
            movie_clock: None,
            subtitles: None,
            subtitles_checked: false,
            subtitle_raster: None,
            subtitle_raster_failed: false,
            subtitle_current: None,
            last_movie_av_clock: None,
            clock: RealtimeClock::new(Instant::now()),
            last_clock_drop_ms: 0,
            renderer,
            last_render_out: None,
            prefetch_scripts: Vec::new(),
            prefetch_scripts_scratch: Vec::new(),
            viewport,
            frame: 0,
            timeline: InputTimeline::new(),
            held: BTreeSet::new(),
            pressed_for: std::collections::BTreeMap::new(),
            deferred_release: BTreeSet::new(),
            pulses: BTreeSet::new(),
            cursor: (0, 0),
            last_frame: None,
            last_surface: None,
            last_screen: None,
            last_report: FrameReport::empty(0),
            last_render: None,
            last_capture_ms: 0.0,
            last_frame_build_ms: 0.0,
            last_preload_ms: 0.0,
            last_preload_assets: 0,
            last_preload_errors: 0,
            tick_history: VecDeque::with_capacity(120),
            render_history: VecDeque::with_capacity(120),
            boot_ms,
            events_drained: 0,
            command_trace: trace,
            frame_digest: frame_digest_env(),
            vm_digest: std::env::var("EUPHORIA_VM_DIGEST")
                .ok()
                .and_then(|path| std::fs::File::create(path).ok())
                .map(std::io::BufWriter::new),
            vm_dump_dir: std::env::var_os("EUPHORIA_VM_DUMP_DIR").map(std::path::PathBuf::from),
            frame_dump_dir: std::env::var_os("EUPHORIA_FRAME_DUMP_DIR").map(std::path::PathBuf::from),
            frame_dump_frames: std::env::var("EUPHORIA_FRAME_DUMP_FRAMES").ok().map(|value| {
                value
                    .split(',')
                    .filter_map(|item| item.trim().parse::<u64>().ok())
                    .collect::<HashSet<u64>>()
            }),
            frame_dump_all: std::env::var("EUPHORIA_FRAME_DUMP_FRAMES")
                .ok()
                .is_some_and(|value| value.trim() == "all"),
            trace_dropped: 0,
            main_finished: false,
            restart_requested: false,
            exited: false,
            suspended: false,
            capture_bridge,
        })
    }
}
