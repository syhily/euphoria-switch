use super::*;
pub struct Engine {
    pub(crate) project: Project,
    pub(crate) opts: EngineOptions,

    pub(crate) identity: crate::identity::Identity,

    pub(crate) uif: Option<crate::uif::UifProfile>,
    pub vm: Option<Vm>,
    pub(crate) graphics_profile: Option<crate::graphics_profile::HostCounters>,
    pub state: Option<Rc<RefCell<GfxState>>>,
    pub(crate) command_text: Rc<RefCell<yu_render::core::TextComposer>>,

    pub(crate) text_applied: usize,
    pub(crate) text_page_seq: u64,
    pub(crate) text_layer_seq: Vec<u8>,

    pub(crate) sound: Option<Arc<Mutex<SoundState>>>,
    pub(crate) sound_prewarm: Option<std::thread::JoinHandle<()>>,

    pub(crate) save_host: Option<SaveHost>,

    pub(crate) sound_diags: Vec<yu_diag::Diag>,

    pub(crate) sound_diags_dropped: u64,

    pub(crate) drained_diags: u64,

    pub(crate) frame_diag_totals: BTreeMap<(String, String, String), FrameDiagTotal>,

    pub(crate) audio: Option<Box<dyn AudioOut>>,

    pub(crate) movie_audio_buf: Vec<i16>,

    pub(crate) movie_audio_file: Option<Vec<u8>>,

    pub(crate) movie_audio_samples: u64,

    pub(crate) movie_audio_track: bool,

    pub(crate) movie_audio_born: bool,

    pub(crate) movie_audio_rate_pending: bool,

    pub(crate) movie_audio_silent_ticks: u32,

    pub(crate) movie_audio_stats_base: yu_sound::movie::MovieAudioStats,

    pub(crate) movie_audio_silent_warned: bool,

    pub(crate) movie_clock: Option<(f64, u64, f64)>,

    pub(crate) clock: RealtimeClock,

    pub(crate) last_clock_drop_ms: u32,
    pub(crate) renderer: Renderer,

    pub(crate) last_render_out: Option<(Arc<Surface>, Arc<RenderReport>, Option<(u64, u32, u32)>)>,
    pub(crate) prefetch_scripts: Vec<u32>,
    pub(crate) prefetch_scripts_scratch: Vec<u32>,
    pub(crate) viewport: Viewport,
    pub frame: u64,
    pub(crate) timeline: InputTimeline,
    pub(crate) held: BTreeSet<String>,

    pub(crate) pressed_for: std::collections::BTreeMap<String, u64>,

    pub(crate) deferred_release: BTreeSet<String>,

    pub(crate) pulses: BTreeSet<String>,
    pub(crate) cursor: (i64, i64),
    pub last_frame: Option<CompositorFrame>,
    pub last_surface: Option<Arc<Surface>>,

    pub(crate) last_screen: Option<(u64, u32, u32)>,
    pub(crate) last_report: FrameReport,
    pub(crate) last_render: Option<Arc<RenderReport>>,

    pub(crate) last_capture_ms: f64,

    pub(crate) last_frame_build_ms: f64,

    pub(crate) last_preload_ms: f64,
    pub(crate) last_preload_assets: u64,
    pub(crate) last_preload_errors: u64,
    pub(crate) tick_history: VecDeque<f64>,
    pub(crate) render_history: VecDeque<f64>,
    pub(crate) boot_ms: f64,
    pub(crate) events_drained: u64,

    pub(crate) command_trace: Option<TraceSink>,

    pub(crate) frame_digest: Option<std::io::BufWriter<std::fs::File>>,

    pub(crate) vm_digest: Option<std::io::BufWriter<std::fs::File>>,

    pub(crate) vm_dump_dir: Option<std::path::PathBuf>,

    pub(crate) frame_dump_dir: Option<std::path::PathBuf>,

    pub(crate) frame_dump_frames: Option<HashSet<u64>>,

    pub(crate) frame_dump_all: bool,
    pub(crate) trace_dropped: u64,

    pub(crate) main_finished: bool,

    pub(crate) restart_requested: bool,

    pub(crate) exited: bool,

    pub(crate) suspended: bool,

    pub(crate) capture_bridge: Option<crate::capture::SharedCapture>,

    pub(crate) subtitles: Option<crate::subtitles::SubtitleStore>,
    pub(crate) subtitles_checked: bool,

    pub(crate) subtitle_raster: Option<crate::subtitles::SubtitleRasterizer>,
    pub(crate) subtitle_raster_failed: bool,

    pub(crate) subtitle_current: Option<(Vec<u8>, usize)>,

    pub(crate) last_movie_av_clock: Option<u64>,
}

impl Engine {
    pub fn set_render_enabled(&mut self, enabled: bool) {
        self.opts.render = enabled;
    }
    pub fn new(mut project: Project, mut opts: EngineOptions) -> CliResult<Self> {
        let boot_started = Instant::now();
        if std::env::var_os("EUPHORIA_COMMAND_TRACE").is_some()
            || std::env::var_os("EUPHORIA_COMMAND_COVERAGE").is_some()
        {
            opts.record_events = true;
        }

        if opts.translate.is_some() {
            opts.tuning.font_fallback = true;
        }

        let requested_compat = opts.compat;
        let (boot_bundle, resolved_compat) = match requested_compat {
            CompatMode::Auto => {
                project.set_checksum_policy(CompatMode::Strict.checksum_policy());
                match boot(&project, &opts) {
                    Ok(bundle) => (bundle, CompatMode::Strict),
                    Err(strict_failure) => {
                        log::warn!(
                            target: "yu-kernel",
                            "[boot] compat-mode=auto: strict startup failed; retrying loose: {strict_failure}"
                        );
                        project.set_checksum_policy(CompatMode::Loose.checksum_policy());
                        match boot(&project, &opts) {
                            Ok(bundle) => (bundle, CompatMode::Loose),
                            Err(loose_failure) => {
                                return Err(Failure::new(
                                    strict_failure.exit,
                                    format!(
                                        "compat mode auto: both strict and loose startup failed\n\
                                         strict: {strict_failure}\n\
                                         loose: {loose_failure}"
                                    ),
                                ));
                            }
                        }
                    }
                }
            }
            mode => {
                project.set_checksum_policy(mode.checksum_policy());
                (boot(&project, &opts)?, mode)
            }
        };
        opts.compat = resolved_compat;
        log::info!(
            target: "yu-kernel",
            "[boot] compat-mode: requested={} resolved={} checksum-policy={:?}",
            requested_compat.as_str(),
            resolved_compat.as_str(),
            project.checksum_policy()
        );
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
                target: "yu-font",
                "[patch] non-CP932 patch route: enabling per-glyph missing-glyph fallback"
            );
        }

        if let Some(font) = patch_font.as_ref() {
            apply_patch_font(&mut opts, font)?;
        }

        if opts.tuning.vm_profile {
            vm.set_command_profile(true);
            vm.set_command_profile_sample(1);
            log::warn!(target: "yu-kernel", "[boot] VM opcode profiling ON");
        }
        let boot_ms = boot_started.elapsed().as_secs_f64() * 1000.0;

        let renderer_started = Instant::now();
        let store = TextureStore::new_with_tuning(
            Box::new(project.mount()?),
            CODEC,
            probe_order.clone(),
            opts.tuning,
        );
        state
            .borrow_mut()
            .set_resident_assets(store.resident_assets());
        let mut renderer = match opts.backend {
            Backend::Soft => Renderer::Soft(SoftRenderer::new_with_tuning(store, opts.tuning)),
            Backend::Wgpu => {
                let wgpu = match &opts.gpu_context {
                    Some(context) => WgpuRenderer::new_with_context_and_tuning(store, context.clone(), opts.tuning),
                    None => {
                        let device = device_options(&opts);
                        WgpuRenderer::new_with_options_and_tuning(store, &device, opts.tuning)
                    }
                }
                .map_err(|d| {
                    Failure::runtime(format!(
                        "wgpu init failed: {d}; try --wgpu-backend/--wgpu-adapter, or switch to --backend soft"
                    ))
                })?;
                let configured = opts.reconcile;
                let check = if opts.reconcile {
                    let store = TextureStore::new_with_tuning(
                        Box::new(project.mount()?),
                        CODEC,
                        probe_order,
                        opts.tuning,
                    );
                    Some(SoftRenderer::new_with_tuning(store, opts.tuning))
                } else {
                    None
                };
                Renderer::Wgpu {
                    renderer: Box::new(wgpu),
                    check,
                    configured,
                }
            }
        };
        if let Some(path) = std::env::var_os("EUPHORIA_PRELOAD_FILE") {
            if let Ok(raw) = std::fs::read(path) {
                let keys: Vec<Vec<u8>> = raw
                    .split(|b| *b == 0)
                    .filter(|path| !path.is_empty())
                    .map(<[u8]>::to_vec)
                    .collect();
                if !keys.is_empty() {
                    let _ = renderer.preload_assets(&keys);
                }
            }
        }
        if let Some(bridge) = capture_bridge.as_mut() {
            match &renderer {
                Renderer::Wgpu { renderer, .. } => {
                    bridge.set_source(renderer.snapshot_source());
                    bridge.set_eager(false);
                }
                Renderer::Soft(_) => bridge.set_eager(true),
            }
        }

        if display.tunnel.is_some() {
            renderer.set_text_tunnel(display.tunnel.clone());
        }

        if let Some(transform) = display.transform.clone() {
            renderer.set_text_transform(transform);
        }

        if !opts.font_bytes.is_empty() {
            renderer.add_font_bytes(&opts.font_bytes);
        }
        let text_warm_ms = if opts.warm_text {
            let started = Instant::now();
            renderer.warm_text();
            started.elapsed().as_secs_f64() * 1000.0
        } else {
            0.0
        };

        match &opts.font {
            FontChoice::Script => {}
            FontChoice::Family(family) => {
                if opts.font_lock {
                    renderer.set_force_font(Some(family.clone()));
                    log::info!(
                        target: "yu-font",
                        "[font] locked by host: all FONT requests -> family \"{family}\" \
                         (script NAME/NO/BNO and in-game selection ignored)"
                    );
                } else {
                    renderer.set_default_font(Some(family.clone()));
                    log::info!(
                        target: "yu-font",
                        "[font] host default family \"{family}\" \
                         (engine-default/empty names map to it; explicit in-game choice still wins)"
                    );
                }
            }
            FontChoice::HostFont(index) => {
                let bytes = opts.font_bytes.get(*index).ok_or_else(|| {
                    Failure::runtime(format!(
                        "FontChoice::HostFont({index}) out of range: font_bytes has {} entries",
                        opts.font_bytes.len()
                    ))
                })?;
                let family = yu_font::families_from_bytes(bytes)
                    .into_iter()
                    .next()
                    .ok_or_else(|| {
                        Failure::runtime(format!(
                        "font_bytes[{index}] has no usable family (fontdb did not recognize it)"
                    ))
                    })?;
                if opts.font_lock {
                    renderer.set_force_font(Some(family.clone()));
                    log::info!(
                        target: "yu-font",
                        "[font] locked by host: font_bytes[{index}] -> family \"{family}\""
                    );
                } else {
                    renderer.set_default_font(Some(family.clone()));
                    log::info!(
                        target: "yu-font",
                        "[font] host default from font_bytes[{index}] -> family \"{family}\""
                    );
                }
            }
        }

        {
            let families = renderer.font_families();
            let default_name = renderer.host_default_cp932();
            let mut engine_families = renderer.engine_default_names_cp932();
            for name in yu_font::ENGINE_DEFAULT_FAMILIES {
                let Ok(bytes) = yu_format::Codec::Cp932.encode(name, b"fontlist") else {
                    continue;
                };
                if !bytes.is_empty() && !engine_families.contains(&bytes) {
                    engine_families.push(bytes);
                }
            }

            for name in ["MS Gothic", "MS PGothic", "MS Mincho", "MS PMincho"] {
                let Ok(bytes) = yu_format::Codec::Cp932.encode(name, b"fontlist") else {
                    continue;
                };
                if !bytes.is_empty() && !engine_families.contains(&bytes) {
                    engine_families.push(bytes);
                }
            }
            log::info!(
                target: "yu-font",
                "[font] host font list for FONTINFO: {} entries ({})",
                families.len(),
                if opts.font_lock {
                    "font lock: in-game selection ignored"
                } else {
                    "in-game selector enabled"
                }
            );
            let mut state = state.borrow_mut();
            state.set_font_families(families);
            state.set_font_selection_meta(default_name, engine_families);
        }
        log::info!(
            target: "yu-cli::engine",
            "startup: boot={boot_ms:.1}ms renderer={:.1}ms text_warm={text_warm_ms:.1}ms total={:.1}ms",
            renderer_started.elapsed().as_secs_f64() * 1000.0,
            boot_started.elapsed().as_secs_f64() * 1000.0
        );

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

            frame_dump_dir: std::env::var_os("EUPHORIA_FRAME_DUMP_DIR")
                .map(std::path::PathBuf::from),

            frame_dump_frames: std::env::var("EUPHORIA_FRAME_DUMP_FRAMES")
                .ok()
                .map(|value| {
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
    pub fn viewport(&self) -> Viewport {
        self.viewport
    }
    pub fn entry(&self) -> &str {
        &self.opts.entry
    }
    pub fn identity(&self) -> &crate::identity::Identity {
        &self.identity
    }
    #[must_use]
    pub fn uif_profile(&self) -> Option<&crate::uif::UifProfile> {
        self.uif.as_ref()
    }
    #[must_use]
    pub fn window_title(&self) -> String {
        let Some(uif) = self.uif.as_ref() else {
            return self.identity.window_title();
        };
        if let Some(title) = uif.window_title.as_deref() {
            return title.to_string();
        }
        let display = uif.apply_ui(self.identity.display_title());
        self.identity.window_title_for(&display)
    }
    pub fn backend(&self) -> &'static str {
        self.renderer.backend_name()
    }
    pub fn wgpu_renderer(&self) -> Option<&WgpuRenderer> {
        match &self.renderer {
            Renderer::Wgpu { renderer, .. } => Some(renderer),
            Renderer::Soft(_) => None,
        }
    }
    pub fn wgpu_renderer_mut(&mut self) -> Option<&mut WgpuRenderer> {
        match &mut self.renderer {
            Renderer::Wgpu { renderer, .. } => Some(renderer),
            Renderer::Soft(_) => None,
        }
    }
    pub fn project(&self) -> &Project {
        &self.project
    }
    pub fn frame(&self) -> u64 {
        self.frame
    }
    pub fn boot_ms(&self) -> f64 {
        self.boot_ms
    }
    pub fn events_drained(&self) -> u64 {
        self.events_drained
    }
    pub fn events_dropped(&self) -> u64 {
        self.vm.as_ref().map(|vm| vm.events_dropped()).unwrap_or(0)
    }
    pub fn last_report(&self) -> &FrameReport {
        &self.last_report
    }
    pub fn restart_requested(&self) -> bool {
        self.restart_requested
    }
    pub fn take_save_diags(&mut self) -> Vec<yu_diag::Diag> {
        self.save_host
            .as_ref()
            .map(|host| {
                host.state()
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .take_diags()
            })
            .unwrap_or_default()
    }
    pub fn gfx_state(&self) -> Option<std::cell::Ref<'_, yu_gfx::GfxState>> {
        self.state.as_ref().map(|state| state.borrow())
    }
    pub fn set_unfused(&mut self, enabled: bool) {
        if let Some(vm) = self.vm.as_mut() {
            vm.set_unfused(enabled);
        }
    }
    pub fn enable_graphics_profile(&mut self) {
        if self.graphics_profile.is_none() {
            self.graphics_profile = self.vm.as_mut().map(crate::graphics_profile::attach);
        }
    }
    pub fn set_native_profile(&mut self, enabled: bool) {
        if let Some(vm) = &mut self.vm {
            vm.set_native_profile(enabled);
        }
    }
    pub fn take_native_profile(&mut self) -> Option<yu_rt::vm::NativeProfile> {
        self.vm.as_mut()?.take_native_profile()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.finish_sound_prewarm();
        self.finish_movie_audio("process exit");

        log::logger().flush();
    }
}
