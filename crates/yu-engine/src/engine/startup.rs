mod renderer_init;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Instant;

use renderer_init::CustomRendererFactory;
use renderer_init::init_renderer_and_fonts;
use yu_model::input::InputTimeline;

use crate::CliResult;
use crate::Failure;
use crate::engine::Engine;
use crate::engine::EngineOptions;
use crate::engine::FrameReport;
use crate::engine::audio::Audio;
use crate::engine::boot::BootBundle;
use crate::engine::clock::RealtimeClock;
use crate::engine::input_track::InputTrack;
use crate::engine::lifecycle_state::LifecycleState;
use crate::engine::movie_audio::MovieAudio;
use crate::engine::options::connect_command_text;
use crate::engine::render_track::RenderTrack;
use crate::engine::report_track::ReportTrack;
use crate::engine::script_prefetch::ScriptPrefetch;
use crate::engine::startup::renderer_init::RendererInitAssets;
use crate::engine::subtitle_track::SubtitleTrack;
use crate::engine::text_state::EngineText;
use crate::project::Project;

impl Engine {
    pub fn new(project: Project, opts: EngineOptions) -> CliResult<Self> {
        Self::start_with(project, opts, None)
    }

    pub fn with_renderer<R>(
        project: Project,
        opts: EngineOptions,
        make: impl FnOnce(yu_render::core::TextureStore) -> R + 'static,
    ) -> CliResult<Self>
    where
        R: yu_render::driver::FrameRenderer + 'static,
    {
        Self::start_with(project, opts, Some(Box::new(move |store| Box::new(make(store)))))
    }

    fn start_with(project: Project, opts: EngineOptions, custom: Option<CustomRendererFactory>) -> CliResult<Self> {
        if !opts.tuning.exact_compute {
            return Err(Failure::runtime(
                "wgpu quad compositor is disabled in yu-engine: RenderTuning.exact_compute must be true",
            ));
        }
        let boot_started = Instant::now();
        let mount = project.shared_mount()?;
        let boot_bundle = crate::engine::boot::boot(&project, &opts)?;
        let BootBundle {
            mut vm,
            state,
            sound,
            viewport,
            save_host,
            probe_order,
            capture_bridge,
            auxiliary_store,
            identity,
            tunnel,
        } = boot_bundle;
        let boot_ms = boot_started.elapsed().as_secs_f64() * 1000.0;
        let text_composer = Rc::new(RefCell::new(yu_render::core::TextComposer::with_tuning(opts.tuning)));
        let default_family = crate::engine::font::default_font_family(&opts)?;
        if let Some(family) = &default_family {
            log::info!(target: "yu-font", "[font] default family \"{family}\" ({:?})", opts.font);
        }
        {
            let mut composer = text_composer.borrow_mut();
            composer.set_tunnel(tunnel.clone());
            if !opts.font_bytes.is_empty() {
                composer.add_font_bytes(&opts.font_bytes);
            }
            if let Some(sheet) = &opts.glyph_sheet
                && let Err(error) = composer.set_glyph_sheet(sheet.clone())
            {
                log::warn!(target: "yu-font", "[glyph-sheet] embedded sheet skipped: {error}");
            }
            composer.set_default_font(default_family);
        }
        let renderer = init_renderer_and_fonts(
            &project,
            &opts,
            RendererInitAssets {
                boot_ms,
                boot_started,
                probe_order,
                mount,
                state: &state,
                tunnel: &tunnel,
                text: Rc::clone(&text_composer),
            },
            custom,
        )?;
        crate::engine::font::apply_default_font_script_aliases(&mut vm, &opts);
        connect_command_text(&mut state.borrow_mut(), text_composer.clone());
        Ok(Self {
            lifecycle: LifecycleState {
                main_finished: false,
                restart_requested: false,
                exited: false,
                suspended: false,
            },
            subtitles: SubtitleTrack {
                subtitles: None,
                subtitles_checked: false,
                subtitle_raster: None,
                subtitle_raster_failed: false,
                subtitle_current: None,
            },
            prefetch: ScriptPrefetch {
                prefetch_scripts: Vec::new(),
                prefetch_scripts_scratch: Vec::new(),
                last_prefetch_scan_frame: 0,
            },
            report: ReportTrack {
                frame_diag_totals: BTreeMap::new(),
                last_report: FrameReport::empty(0),
                last_catch_up: Default::default(),
            },
            render: RenderTrack {
                renderer,
                last_render_out: None,
                viewport,
                last_frame: None,
                last_surface: None,
                last_render: None,
                last_frame_build_ms: 0.0,
            },
            input: InputTrack {
                timeline: InputTimeline::new(),
                held: BTreeSet::new(),
                pressed_for: std::collections::BTreeMap::new(),
                deferred_release: BTreeSet::new(),
                pulses: BTreeSet::new(),
                released_for_next: BTreeSet::new(),
                repressed_for_next: BTreeSet::new(),
                cursor: (0, 0),
            },
            movie_audio: MovieAudio {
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
                last_movie_av_clock: None,
            },
            audio: Audio {
                audio: None,
                sound,
                sound_prewarm: None,
                sound_diags: Vec::new(),
            },
            text: EngineText {
                text_composer,
                text_applied: 0,
                text_page_seq: 0,
                text_layer_seq: Vec::new(),
            },
            project,
            opts,
            identity,
            vm: Some(vm),
            state: Some(state),
            save_host,
            clock: RealtimeClock::new(Instant::now()),
            frame: 0,
            capture_bridge,
            auxiliary_store,
        })
    }
}
