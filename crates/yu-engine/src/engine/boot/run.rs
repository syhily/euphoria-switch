mod save_audio;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use save_audio::init_sound_and_save;
use yu_gfx::GfxConfig;
use yu_gfx::GfxHost;
use yu_gfx::GfxState;
use yu_gfx::Viewport;
use yu_gfx::probe_order_from_codes;
use yu_render::core::TextureStore;
use yu_save::NativeSaveFs;
use yu_vfs::ChecksumPolicy;
use yu_vm::BootConfig;
use yu_vm::Vm;

use crate::CliResult;
use crate::Failure;
use crate::engine::EngineOptions;
use crate::engine::boot::BootBundle;
use crate::engine::boot::StoreSampler;
use crate::engine::boot::host_paths;
use crate::engine::boot::read_save_path_type;
use crate::engine::boot::resolve_math3d_scale;
use crate::project::CODEC;
use crate::project::Project;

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
    yu_save::ensure_save_root(&save_root, &NativeSaveFs)
        .map_err(|e| Failure::runtime(format!("failed to create the save root {}: {e}", save_root.display())))?;
    let mount_started = Instant::now();
    let source = project.open_source()?;
    let aux = project.open_aux()?;
    log::info!(
        target: "yu-cli::engine",
        "startup: mount sources={:.1}ms",
        mount_started.elapsed().as_secs_f64() * 1000.0
    );
    let translate_started = Instant::now();
    crate::host_ui::report_boot_progress("mount", "mounting game data…");
    let script_key = project.resolve_script_key(opts.script_key)?;
    log::info!(
        target : "yu-cli::engine", "script key: {} (source={})", script_key.hex(),
        script_key.source.describe()
    );
    let patch_profile = opts.patch.profile(project)?;
    log::info!(
        target : "yu-cli::engine", "patch: {} evidence={:?}", patch_profile.summary(),
        patch_profile.evidence
    );
    let mut display = patch_profile.display();
    let translation = if let Some(bytes) = opts.yusub.as_deref() {
        let aot = yu_vm::translation::yusub::Yusub::from_bytes(bytes)
            .map_err(|d| Failure::runtime(format!("embedded translation AOT decode failed: {d}")))?;
        let summary = format!(
            "words={} scenario_units_files={} literals_sites={} calls={}",
            aot.table.word_count(),
            aot.table.scenario_count(),
            aot.table.literals_count(),
            aot.table.call_count(),
        );
        log::info!(target: "yu-cli::engine", "translate: precompiled AOT ({summary})");
        display.default = aot.display.default;
        if aot.display.tunnel.is_some() {
            display.tunnel = aot.display.tunnel;
        }
        Some(aot.table)
    } else if let Some(bytes) = opts.translate_bytes.as_deref() {
        let loaded = crate::translation::load_bytes(
            bytes,
            "embedded translate.json",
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
            "translate: {} (source=embedded bytes)",
            loaded.report.summary()
        );
        display = loaded.display;
        Some(loaded.table)
    } else {
        match &opts.translate {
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
                    log::warn!(target : "yu-cli::engine", "translate: {warning}");
                }
                log::info!(
                    target : "yu-cli::engine", "translate: {} (source={})", loaded.report
                    .summary(), path.display()
                );
                display = loaded.display;
                Some(loaded.table)
            }
            None => None,
        }
    };
    let patch_font = patch_profile.font.clone();
    let uif = patch_profile.uif.clone();
    let font_fallback = patch_profile.execution != yu_format::Codec::Cp932;
    let yscf_lenient = project.checksum_policy() == ChecksumPolicy::Loose;
    if yscf_lenient {
        log::info!(
            target : "yu-kernel",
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
        system_root: Some(crate::host_paths::resolve_system_root(&save_root, &opts.path_overrides)),
        save_path_type: i64::from(read_save_path_type(project.root(), project.aux_root())),
        disk_free_bytes: yu_vfs::disk::free_bytes(&save_root),
        codecs: patch_profile.codecs(),
        display: display.clone(),
        translation,
        math3d_position_scale: resolve_math3d_scale(opts, project),
        yscf_lenient,
        ..BootConfig::default()
    };
    log::info!(
        target: "yu-cli::engine",
        "startup: patch+translate done in {:.1}ms",
        translate_started.elapsed().as_secs_f64() * 1000.0
    );
    crate::host_ui::report_boot_progress("tables", "loading scripts and tables…");
    let mut vm =
        Vm::boot_with_aux(source, Some(aux), boot).map_err(|d| Failure::runtime(format!("boot failed: {d}")))?;
    crate::host_ui::report_boot_progress("vm", "initializing the VM…");
    let identity = crate::identity::Identity::from_boot(
        project,
        &vm.tables().boot.config.title,
        vm.tables().boot.yscm.version,
        opts.with_icon,
    );
    log::info!(target : "yu-cli::engine", "identity: {}", identity.summary());
    log::info!(
        target : "yu-cli::engine", "startup: vm boot (tables/entry/script)={:.1}ms",
        boot_started.elapsed().as_secs_f64() * 1000.0
    );
    let viewport = Viewport::new(vm.tables().boot.config.width, vm.tables().boot.config.height);
    if viewport.width == 0 || viewport.height == 0 {
        return Err(Failure::runtime(format!(
            "invalid project yscfg viewport: {}x{}",
            viewport.width, viewport.height
        )));
    }
    let probe_order = {
        let from_config = probe_order_from_codes(&vm.tables().boot.config.image_ext_order);
        if from_config.is_empty() {
            yu_gfx::frame::default_probe_order()
        } else {
            from_config
        }
    };
    let gfx_config = GfxConfig::new(viewport)
        .with_display(display.clone())
        .with_button_number_info(false);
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
    let gfx_mount_started = Instant::now();
    let mut gfx_host = GfxHost::new(state.clone());
    if let Ok(source) = project.open_source() {
        let mut sampler_store = TextureStore::new_with_tuning(source, CODEC, probe_order.clone(), opts.tuning);
        sampler_store.set_resident_assets(state.borrow().resident_assets());
        let sampler = Rc::new(RefCell::new(sampler_store));
        {
            let loader = Rc::clone(&sampler);
            let decoded = sampler.borrow().resident_assets();
            let shared = state.borrow().resident_assets();
            state.borrow_mut().set_asset_loader(move |key| {
                let pixels = loader.borrow_mut().load_shared(key)?;
                if decoded.has_alpha_channel(key) {
                    shared.set_alpha_channel(Rc::from(key), true);
                }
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
    log::info!(
        target: "yu-cli::engine",
        "startup: gfx hosts (extra mounts + capture)={:.1}ms",
        gfx_mount_started.elapsed().as_secs_f64() * 1000.0
    );
    vm.set_graphics_host(Box::new(gfx_host));
    vm.set_movie_host(crate::movie::build_movie_host(opts));
    let (save_host, sound_state) = init_sound_and_save(opts, project, &save_root, &mut vm)?;
    log::info!(
        target : "yu-cli::engine", "startup: boot rest (gfx hosts/sound/save)={:.1}ms total_boot={:.1}ms",
        gfx_mount_started.elapsed().as_secs_f64() * 1000.0,
        boot_started.elapsed().as_secs_f64() * 1000.0
    );
    Ok(BootBundle {
        vm,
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
