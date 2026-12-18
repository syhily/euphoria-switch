use super::*;
pub(crate) fn boot(project: &Project, opts: &EngineOptions) -> CliResult<BootBundle> {
    let boot_started = Instant::now();

    struct ResetBootProgress;
    impl Drop for ResetBootProgress {
        fn drop(&mut self) {
            crate::host_ui::finish_boot_progress();
        }
    }
    let _boot_progress_reset = ResetBootProgress;
    crate::host_ui::report_boot_progress("project", "reading project data…");

    let save_root: std::path::PathBuf = match &opts.save_root {
        Some(dir) => dir.clone(),
        None => project.root().join("save"),
    };
    yu_save::ensure_save_root_with(&save_root, &NativeSaveFs::default()).map_err(|e| {
        Failure::runtime(format!(
            "failed to create the save root {}: {e}",
            save_root.display()
        ))
    })?;
    let source = project.open_source()?;
    let aux = project.open_aux()?;
    crate::host_ui::report_boot_progress("mount", "mounting game data…");

    let script_key = project.resolve_script_key(opts.script_key)?;
    log::info!(
        target: "yu-cli::engine",
        "script key: {} (source={})",
        script_key.hex(),
        script_key.source.describe()
    );

    let patch_profile = opts.patch.profile(project)?;
    log::info!(
        target: "yu-cli::engine",
        "patch: {} evidence={:?}",
        patch_profile.summary(),
        patch_profile.evidence
    );
    let mut display = patch_profile.display();

    let translation = match &opts.translate {
        Some(path) => {
            let loaded = crate::translation::load(
                path,
                &patch_profile,
                source.as_ref(),
                Some(aux.as_ref()),
                script_key.bytes,
                opts.true_names,
            )?;
            for warning in &loaded.report.warnings {
                log::warn!(target: "yu-cli::engine", "translate: {warning}");
            }
            log::info!(
                target: "yu-cli::engine",
                "translate: {} (source={})",
                loaded.report.summary(),
                path.display()
            );
            display = loaded.display;
            Some(loaded.table)
        }
        None => None,
    };

    let patch_font = patch_profile.font.clone();
    let uif = patch_profile.uif.clone();

    let font_fallback = patch_profile.execution != yu_format::Codec::Cp932;
    let yscf_lenient = project.checksum_policy() == ChecksumPolicy::Loose;
    if yscf_lenient {
        log::info!(
            target: "yu-kernel",
            "[boot] yscfg lenient parsing: clamping title length to remaining file bytes (compat=loose)"
        );
    }
    let boot = BootConfig {
        entry_label: opts.entry.clone(),
        fps: opts.fps,

        local_time: opts.local_time,
        record_events: opts.record_events,
        debug_mode: opts.debug_mode,
        screen_color: opts.screen_color,
        dx_mode: opts.dx_mode,
        os_sound: opts.os_sound,
        media_readonly: opts.media_readonly,
        frame_ms: opts.frame_ms(),
        script_key: script_key.bytes,

        paths: host_paths(&save_root, &opts.path_overrides),

        save_root: Some(save_root.clone()),
        system_root: Some(crate::host_paths::resolve_system_root(
            &save_root,
            &opts.path_overrides,
        )),

        save_path_type: i64::from(read_save_path_type(project.root(), project.aux_root())),

        disk_free_bytes: yu_platform::disk::free_bytes(&save_root),
        codecs: patch_profile.codecs(),
        display: display.clone(),
        translation,
        math3d_position_scale: resolve_math3d_scale(opts, project),
        sjis_lead_remap: crate::sjis_remap::detect(project.root()).map(|(value, _)| value),
        yscf_lenient,
        ..BootConfig::default()
    };
    crate::host_ui::report_boot_progress("tables", "loading scripts and tables…");
    let mut vm = Vm::boot_with_aux(source, Some(aux), boot)
        .map_err(|d| Failure::runtime(format!("boot failed: {d}")))?;
    if let Some(capacity) = std::env::var("EUPHORIA_EVENT_CAPACITY")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
    {
        vm = vm.with_event_capacity(capacity);
    }
    if let Some(limit) = std::env::var("EUPHORIA_VM_COMMAND_LIMIT")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
    {
        vm.set_command_limit(Some(limit));
    }
    if std::env::var_os("EUPHORIA_COMMAND_TRACE_STATE_VM").is_some() {
        vm.set_command_state_recording(true);
    }
    crate::host_ui::report_boot_progress("vm", "initializing the VM…");

    if vm.semantics().is_v555_family() {
        vm.install_other_runtime();
    }

    let identity = crate::identity::Identity::from_boot(
        project,
        &vm.tables().boot.config.title,
        vm.tables().boot.yscm.version,
        opts.with_icon,
    );
    log::info!(target: "yu-cli::engine", "identity: {}", identity.summary());
    log::info!(
        target: "yu-cli::engine",
        "startup: vm boot (tables/entry/script)={:.1}ms",
        boot_started.elapsed().as_secs_f64() * 1000.0
    );
    let viewport = Viewport::new(
        vm.tables().boot.config.width,
        vm.tables().boot.config.height,
    );
    if viewport.width == 0 || viewport.height == 0 {
        return Err(Failure::runtime(format!(
            "invalid project yscfg viewport: {}x{}",
            viewport.width, viewport.height
        )));
    }
    let probe_order = {
        let from_config = if vm.tables().boot.yscm.version == 500 {
            probe_order_from_codes_v500(&vm.tables().boot.config.image_ext_order)
        } else {
            probe_order_from_codes(&vm.tables().boot.config.image_ext_order)
        };
        if from_config.is_empty() {
            yu_gfx::frame::default_probe_order()
        } else {
            from_config
        }
    };
    let mut gfx_config = GfxConfig::new(viewport)
        .with_display(display.clone())
        .with_button_number_info(vm.semantics().is_v555_family());

    if !vm.tables().boot.config.layout.has_image_ext_order() {
        gfx_config = gfx_config.with_image_probe_order(probe_order.clone());
    }
    gfx_config.cg_timing = opts.tuning.cg_timing;
    crate::host_ui::report_boot_progress("render", "initializing rendering…");
    let mut gfx_state = GfxState::from_tables(&vm.tables().boot, gfx_config)
        .map_err(|d| Failure::runtime(format!("GfxState construction failed: {d}")))?;

    gfx_state.set_filter(yu_gfx::TextureFilter::engine_settings(
        yu_gfx::FilterMode::Linear,
        yu_gfx::FilterMode::Linear,
        yu_gfx::MipFilter::Point,
    ));
    let state = Rc::new(RefCell::new(gfx_state));

    {
        let gfx = Rc::clone(&state);
        vm.set_text_layer_probe(Some(Box::new(move |id: &[u8]| {
            gfx.try_borrow().ok().and_then(|g| g.text_layer_surface(id))
        })));
    }
    let mut gfx_host = GfxHost::new(state.clone());

    if let Ok(source) = project.open_source() {
        let sampler = Rc::new(RefCell::new(TextureStore::new_with_tuning(
            source,
            CODEC,
            probe_order.clone(),
            opts.tuning,
        )));
        {
            let loader = Rc::clone(&sampler);
            let decoded = sampler.borrow().resident_assets();
            let shared = state.borrow().resident_assets();
            state.borrow_mut().set_asset_loader(move |key| {
                let pixels = loader.borrow_mut().load_shared(key)?;
                shared.set_alpha_channel(Rc::from(key), decoded.has_alpha_channel(key));
                Some(pixels)
            });
        }
        gfx_host.set_texture_sampler(Box::new(StoreSampler {
            store: Rc::clone(&sampler),
        }));
    }

    let capture_bridge = if let Ok(source) = project.open_source() {
        let capture = Rc::new(RefCell::new(crate::capture::GfxCapture::new(
            TextureStore::new_with_tuning(source, CODEC, probe_order.clone(), opts.tuning),
            project.overlay().clone(),
        )));
        let bridge = crate::capture::SharedCapture(capture);
        bridge.connect_glyph_loader(&mut state.borrow_mut());
        gfx_host.set_layer_capture(Box::new(bridge.clone()));
        Some(bridge)
    } else {
        None
    };
    let trace = TraceSink::from_env();
    let gfx_host: Box<dyn yu_vm::event::GraphicsHost> = match trace.clone() {
        Some(sink) => Box::new(TraceHost {
            inner: Box::new(gfx_host),
            sink,
            rows_name: None,
            frame: 0,
        }),
        None => Box::new(gfx_host),
    };
    vm.set_graphics_host(gfx_host);

    vm.set_movie_host(crate::movie::build_movie_host(opts));
    let sound_state = if opts.os_sound {
        let loader = VfsSoundLoader {
            source: project.open_source()?,
        };

        let sound_state = Arc::new(Mutex::new({
            let mut sound = SoundState::new(Box::new(loader));

            sound.set_probe_opus(vm.semantics().is_v555_family());
            sound
        }));
        let yscm = vm.tables().boot.yscm.clone();
        vm.set_sound_host(Box::new(SoundHost::new(sound_state.clone(), yscm)));
        Some(sound_state)
    } else {
        None
    };

    let save_host = {
        let save_state = Arc::new(Mutex::new(SaveState::new(save_root.clone(), true)));

        if let Ok(mut state) = save_state.lock() {
            let codec = opts
                .save_codec
                .unwrap_or_else(|| detect_block_codec(project.root()));
            state.set_block_codec(codec);

            if vm.semantics().save_image == yu_vm::semantics::SaveImageMode::V555 {
                state.set_image_layout_override(Some(yu_save::image_block::LAYOUT_V555));
            }

            state.set_duplicate_dno_error(vm.semantics().save_mem_pack);

            if let Some(version) = detect_save_container_version(project.root()) {
                state.set_container_version(version);

                let wire = yu_save::profile::profile_for(version)
                    .map(|p| p.scriptpos)
                    .unwrap_or(yu_vm::scriptpos::WIRE_GOSUB_U8);
                vm.set_scriptpos_wire(wire);
            }
        }
        let yscm = vm.tables().boot.yscm.clone();
        let host = SaveHost::new(save_state, yscm);

        host.state()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .refresh_slots();
        vm.set_save_host(Box::new(host.clone()));
        Some(host)
    };
    log::info!(
        target: "yu-cli::engine",
        "startup: boot rest (gfx/sound/save)={:.1}ms",
        boot_started.elapsed().as_secs_f64() * 1000.0
    );
    Ok(BootBundle {
        vm,
        trace,
        state,
        sound: sound_state,
        save_host,
        viewport,
        probe_order,
        capture_bridge,
        identity,
        display,
        patch_font,
        uif,
        font_fallback,
    })
}
