use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Instant;

use yu_gfx::GfxConfig;
use yu_gfx::GfxHost;
use yu_gfx::GfxState;
use yu_gfx::Viewport;
use yu_gfx::probe_order_from_codes;
use yu_render::core::TextureStore;
use yu_save::NativeSaveFs;
use yu_save::SaveHost;
use yu_save::SaveState;
use yu_sound::SoundHost;
use yu_sound::SoundState;
use yu_vm::BootConfig;
use yu_vm::Vm;

use crate::CliResult;
use crate::Failure;
use crate::engine::EngineOptions;
use crate::engine::boot::BootBundle;
use crate::engine::boot::StoreSampler;
use crate::engine::boot::host_paths;
use crate::engine::boot::read_save_path_type;
use crate::engine::sound::VfsSoundLoader;
use crate::project::Project;

pub(crate) fn boot(project: &Project, opts: &EngineOptions) -> CliResult<BootBundle> {
    let boot_started = Instant::now();
    let save_root: std::path::PathBuf = match &opts.save_root {
        Some(dir) => dir.clone(),
        None => project.root().join("save"),
    };
    yu_save::ensure_save_root(&save_root, &NativeSaveFs)
        .map_err(|e| Failure::runtime(format!("failed to create the save root {}: {e}", save_root.display())))?;
    let mount_started = Instant::now();
    let mount = project.shared_mount()?;
    let aux = project.open_aux()?;
    log::info!(
        target: "yu-cli::engine",
        "startup: mount sources={:.1}ms",
        mount_started.elapsed().as_secs_f64() * 1000.0
    );
    let translate_started = Instant::now();
    let script_key = yu_format::key::SCRIPT_KEY;
    let mut tunnel: Option<yu_format::text::TunnelTable> = None;
    let translation = if let Some(bytes) = opts.yusub.as_deref() {
        let aot = yu_format::translation::yusub::Yusub::from_bytes(bytes)
            .map_err(|d| Failure::runtime(format!("embedded yusub decode failed: {d}")))?;
        log::info!(
            target: "yu-cli::engine",
            "translate: precompiled yusub (words={} scenario_files={} literals_sites={} calls={})",
            aot.table.word_count(),
            aot.table.scenario_count(),
            aot.table.literals_count(),
            aot.table.call_count(),
        );
        if aot.tunnel.is_some() {
            tunnel = aot.tunnel;
        }
        Some(aot.table)
    } else {
        None
    };
    let boot = BootConfig {
        entry_label: crate::ENTRY_LABEL.to_string(),
        local_time: opts.local_time,
        script_key,
        paths: host_paths(&save_root, &opts.path_overrides),
        save_root: Some(save_root.clone()),
        system_root: Some(crate::host_paths::resolve_system_root(&save_root, &opts.path_overrides)),
        save_path_type: i64::from(read_save_path_type(project.root(), project.aux_root())),
        disk_free_bytes: yu_vfs::disk::free_bytes(&save_root),
        tunnel: tunnel.clone(),
        translation,
        math3d_position_scale: 1.28,
        ..BootConfig::default()
    };
    log::info!(
        target: "yu-cli::engine",
        "startup: patch+translate done in {:.1}ms",
        translate_started.elapsed().as_secs_f64() * 1000.0
    );
    let mut vm = Vm::boot_with_aux(Box::new(std::sync::Arc::clone(&mount)), Some(aux), boot)
        .map_err(|d| Failure::runtime(format!("boot failed: {d}")))?;
    let identity =
        crate::identity::Identity::from_boot(project, &vm.tables().boot.config.title, vm.tables().boot.yscm.version);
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
    let gfx_config = GfxConfig::new(viewport).with_button_number_info(false);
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
        vm.script_text.set_text_layer_probe(Some(Box::new(move |id: &[u8]| {
            gfx.try_borrow().ok().and_then(|g| g.text_layer_surface(id))
        })));
    }
    let gfx_mount_started = Instant::now();
    let mut gfx_host = GfxHost::new(state.clone());
    let auxiliary_tuning = yu_render::core::RenderTuning {
        prefetch: false,
        prefetch_mb: 0,
        asset_cache_mb: opts.tuning.asset_cache_mb.min(16),
        ..opts.tuning
    };
    let mut auxiliary_store = TextureStore::new_with_tuning(
        Box::new(std::sync::Arc::clone(&mount)),
        probe_order.clone(),
        auxiliary_tuning,
    );
    auxiliary_store.set_resident_assets(state.borrow().assets.resident_assets());
    let auxiliary_store = Rc::new(RefCell::new(auxiliary_store));
    let sampler = Rc::clone(&auxiliary_store);
    {
        let loader = Rc::clone(&sampler);
        state.borrow_mut().assets.set_asset_loader(move |key, kind| {
            let pixels = loader.borrow_mut().load_shared(key, kind)?;
            Some(pixels)
        });
        let prober = Rc::clone(&sampler);
        state
            .borrow_mut()
            .assets
            .set_alpha_prober(move |key| prober.borrow_mut().probe_alpha_channel(key));
    }
    gfx_host.set_texture_sampler(Box::new(StoreSampler { store: sampler }));

    let capture = Rc::new(RefCell::new(crate::capture::GfxCapture::with_store(Rc::clone(
        &auxiliary_store,
    ))));
    let bridge = crate::capture::SharedCapture(capture);
    bridge.connect_glyph_loader(&mut state.borrow_mut());
    gfx_host.set_layer_capture(Box::new(bridge.clone()));
    log::info!(
        target: "yu-cli::engine",
        "startup: gfx hosts (auxiliary stores + capture)={:.1}ms",
        gfx_mount_started.elapsed().as_secs_f64() * 1000.0
    );
    vm.set_graphics_host(Box::new(gfx_host));
    vm.hosts.set_movie_host(crate::movie::build_movie_host());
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
        capture_bridge: Some(bridge),
        auxiliary_store,
        identity,
        tunnel,
    })
}

type SoundAndSave = (Option<SaveHost>, Option<Arc<Mutex<SoundState>>>);
pub(crate) fn init_sound_and_save(
    _opts: &EngineOptions,
    project: &Project,
    save_root: &std::path::Path,
    vm: &mut Vm,
) -> crate::CliResult<SoundAndSave> {
    let loader = VfsSoundLoader {
        source: Box::new(project.shared_mount()?),
    };
    let sound_state = Arc::new(Mutex::new(SoundState::new(Box::new(loader))));
    let yscm = vm.tables().boot.yscm.clone();
    vm.hosts
        .set_sound_host(Box::new(SoundHost::new(Arc::clone(&sound_state), yscm)));
    let sound_state = Some(sound_state);
    let save_host = {
        let save_state = Arc::new(Mutex::new(SaveState::new(save_root, true)));
        let yscm = vm.tables().boot.yscm.clone();
        let host = SaveHost::new(save_state, yscm);
        host.state()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .refresh_slots();
        vm.hosts.set_save_host(Box::new(host.clone()));
        Some(host)
    };
    Ok((save_host, sound_state))
}
