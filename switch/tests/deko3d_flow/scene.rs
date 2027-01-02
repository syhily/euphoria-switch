use std::ptr::NonNull;
use std::rc::Rc;

use euphoria_switch::app_flow::SplashGate;
use euphoria_switch::deko3d::block_histogram;
use euphoria_switch::deko3d::ffi::DkBarrier;
use euphoria_switch::deko3d::memory_stats;
use euphoria_switch::dk_present::CursorArgs;
use euphoria_switch::dk_present::CursorKind;
use euphoria_switch::scene::ScenePresenter;
use raw_window_handle::AndroidDisplayHandle;
use raw_window_handle::AndroidNdkWindowHandle;
use raw_window_handle::RawDisplayHandle;
use raw_window_handle::RawWindowHandle;
use yu_gfx::BlendMode;
use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::MaskTransform;
use yu_gfx::Op;
use yu_gfx::Pass;
use yu_gfx::PassTarget;
use yu_gfx::TextureRef;
use yu_gfx::TransitionDraw;
use yu_gfx::Viewport;
use yu_render::core::RenderTuning;
use yu_render::core::Surface;
use yu_render::core::TextureStore;
use yu_render::driver::FrameRenderer;
use yu_render::wgpu::DeviceOptions;
use yu_render::wgpu::GpuContext;
use yu_render::wgpu::WgpuRenderer;
use yu_vfs::MemSource;

use crate::suite::assert_no_leaks;
use crate::suite::instance;
use crate::suite::serial_lock;
use crate::suite::state;

#[test]
fn streaming_scene_uses_exact_dksh_then_presents_without_cpu_round_trip() {
    let _guard = serial_lock();
    state().lock().fence_done_times = u32::MAX;
    let ctx = GpuContext::new(&DeviceOptions {
        backends: Some(wgpu::Backends::GL),
        instance: Some(instance().into_wgpu()),
        ..Default::default()
    })
    .unwrap();
    let target = wgpu::SurfaceTargetUnsafe::RawHandle {
        raw_display_handle: Some(RawDisplayHandle::Android(AndroidDisplayHandle::new())),
        raw_window_handle: RawWindowHandle::AndroidNdk(AndroidNdkWindowHandle::new(NonNull::dangling())),
    };
    // SAFETY: Only the mock deko3d instance sees the opaque window token and it never dereferences it.
    let surface = unsafe { ctx.instance.create_surface_unsafe(target) }.unwrap();
    let mut presenter = ScenePresenter::new(ctx.clone(), surface, (1280, 720)).unwrap();
    assert!(presenter.splash(&Surface::new(8, 8, [1, 2, 3, 255])).unwrap());
    let (w, h) = (1024, 768);
    let mut store = TextureStore::new(Box::new(MemSource::new()), vec![]);
    for key in [b"bg", b"fg", b"mk"] {
        store.insert_rgba(key, w, h, [80, 90, 100, 255].repeat((w * h) as usize));
    }
    let mut renderer = WgpuRenderer::new_with_context_and_tuning(
        store,
        ctx.clone(),
        RenderTuning {
            exact_compute: true,
            ..Default::default()
        },
    )
    .unwrap();
    let layer = |key: &str, blend, alpha_aware| {
        Rc::new(Layer {
            id: LayerId::new(key),
            texture: TextureRef::Asset(key.as_bytes().to_vec().into()),
            blend,
            alpha_aware,
            ..Default::default()
        })
    };
    let bg = layer("bg", BlendMode::Normal, false);
    let fg = layer("fg", BlendMode::Normal, true);
    let screen = layer("fg", BlendMode::Screen, false);
    let mask = |alpha| {
        Op::Transition(TransitionDraw {
            layer: Rc::new(Layer { alpha, ..(*bg).clone() }),
            from: bg.texture.clone(),
            to: Some(TextureRef::Asset(b"mk".to_vec().into())),
            to_base: None,
            fade: 0.0,
            t: 128,
            ta: 2,
            tid: None,
            from_layer: None,
            to_layer: None,
            mask_transform: MaskTransform {
                reverse: false,
                flip_h: false,
                flip_v: false,
            },
        })
    };
    let mut frame = CompositorFrame::new(1, Viewport::new(w, h));
    frame.passes.push(Pass {
        target: PassTarget::Screen,
        clear: Some(Clear::default_black()),
        ops: vec![
            Op::Layer(bg.clone()),
            Op::Layer(fg.clone()),
            Op::Layer(screen.clone()),
            mask(128),
            mask(256),
        ],
    });
    frame.layers = vec![bg, fg, screen];
    let result = renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(result.stats.readback_bytes, 0);
    assert_eq!(result.report.skipped_ops_total, 0);
    let mut gate = SplashGate::new(false);
    let cursor = Some(CursorArgs {
        kind: CursorKind::Arrow,
        x: 0.0,
        y: 767.0,
    });
    assert!(
        presenter
            .present(&renderer, None, (1280, 720), true, &mut gate)
            .unwrap()
    );
    assert!(
        presenter
            .present(&renderer, None, (1280, 720), false, &mut gate)
            .unwrap(),
        "an unchanged frame is presented again like the desktop hosts"
    );
    assert!(
        presenter
            .present(&renderer, cursor, (1280, 720), false, &mut gate)
            .unwrap()
    );
    assert!(
        presenter
            .present(&renderer, cursor, (1920, 1080), false, &mut gate)
            .unwrap()
    );
    presenter.resume();
    assert!(
        presenter
            .present(&renderer, cursor, (1920, 1080), false, &mut gate)
            .unwrap()
    );
    {
        let g = state().lock();
        assert_eq!(
            g.present_calls.len(),
            6,
            "the splash and every present call reach the swapchain"
        );
        assert_eq!(g.dispatches.len(), 13, "{:?}", g.dispatches);
        let planned_keys: std::collections::BTreeSet<String> = yu_shader::plan::stages()
            .iter()
            .map(|variant| {
                yu_shader::plan::deko3d_glsl(variant, &mut Default::default())
                    .unwrap()
                    .key
            })
            .collect();
        assert_eq!(
            g.shader_init_calls,
            planned_keys.len(),
            "every distinct planned stage is initialized exactly once by prewarm and the scene"
        );
        assert_eq!(g.readbacks, 0);
        assert!(g.dispatch_barriers.windows(2).all(|b| b[0] < b[1]));
        assert!(
            g.dispatch_barriers
                .iter()
                .all(|&at| g.barrier_log[at].0 == DkBarrier::DkBarrier_Primitives),
            "exact dispatches are ordered by Primitives barriers instead of Full: {:?}",
            g.barrier_log
        );
        assert!(
            g.full_barriers.len() == 1,
            "a joined exact sequence emits exactly one Full barrier at compute pass entry: {:?}",
            g.full_barriers
        );
        assert!(!g.compute_uniforms.is_empty());
        assert!(
            g.compute_uniforms
                .iter()
                .all(|&(slot, addr, bytes)| slot == 0 && addr % 256 == 0 && bytes == 96)
        );
        assert!(g.compute_uniforms.windows(2).any(|pair| pair[0].1 + 256 == pair[1].1));
        assert!(!g.compute_storage.is_empty());
        assert!(
            g.compute_storage
                .iter()
                .all(|&(slot, addr, bytes)| slot == 0 && addr % 32 == 0 && bytes >= 405504)
        );
        assert!(g.image_handles.len() >= 2 && !g.sampled_handles.is_empty());
        assert!(
            g.image_handles
                .iter()
                .all(|id| *id > 0 && !g.sampled_handles.contains(id))
        );
        assert!(g.sampled_handles.iter().all(|id| *id > 0));
    }
    drop(renderer);
    drop(presenter);
    drop(ctx);
    assert_no_leaks();
}

#[test]
fn host_factory_ticks_with_the_injected_switch_context() {
    let _guard = serial_lock();
    state().lock().fence_done_times = u32::MAX;
    let ctx = GpuContext::new(&DeviceOptions {
        backends: Some(wgpu::Backends::GL),
        instance: Some(instance().into_wgpu()),
        ..Default::default()
    })
    .unwrap();
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/yu-switch-gpu-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    yu_test_support::synthetic::write_engine_fixture(&root).unwrap();
    let config = yu_host::EngineFactoryConfig {
        gpu_context: Some(ctx),
        prefetch_mb: Some(64),
        asset_cache_mb: Some(128),
        ..Default::default()
    };
    let mut engine = yu_host::create_engine_configured(&root, &root.join("save"), None, &config).unwrap();
    let frame = engine.tick_realtime().unwrap();
    assert!(frame.report.rendered);
    let renderer = engine.wgpu_renderer().unwrap();
    assert!(renderer.screen_target().is_some());
    assert!(renderer.tuning.exact_compute);
    assert_eq!(renderer.tuning.asset_cache_mb, 128);
    drop(engine);
    drop(config);
    std::fs::remove_dir_all(root).unwrap();
    assert_no_leaks();
}

#[test]
fn switch_engine_prewarms_settings_textures_from_the_localization_overlay() {
    let _guard = serial_lock();
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let game = repo.join("game");
    if !game.join("pac/cgsys.ypf").is_file() {
        eprintln!("skipping: game/pac not present");
        return;
    }
    let save_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("target/yu-switch-prewarm-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&save_root);
    std::fs::create_dir_all(&save_root).unwrap();
    state().lock().fence_done_times = u32::MAX;
    let ctx = GpuContext::new(&DeviceOptions {
        backends: Some(wgpu::Backends::GL),
        instance: Some(instance().into_wgpu()),
        ..Default::default()
    })
    .unwrap();
    let mut engine = euphoria_switch::create_switch_engine(&game, &save_root, &ctx).unwrap();
    let renderer = engine.wgpu_renderer_mut().unwrap();
    let expected = yu_render::core::texture::decode_asset(
        include_bytes!("../../../localization/assets/cgsys/config/back_system.png"),
        renderer.tuning,
    )
    .unwrap();
    let prewarmed = renderer
        .textures_mut()
        .resolve_shared(b"cgsys/config/back_system", yu_gfx::HoldKind::Transient)
        .unwrap();
    assert_eq!(
        prewarmed.get().rgba,
        expected.rgba,
        "the prewarmed settings background must come from the embedded localization, not the original pack"
    );
    drop(engine);
    drop(ctx);
    std::fs::remove_dir_all(&save_root).unwrap();
    assert_no_leaks();
}

#[test]
#[ignore = "requires local game data"]
fn title_settings_through_switch_hal() {
    run_title_and_choice(false);
}

#[test]
#[ignore = "requires local game data and a desktop GPU"]
fn dialogue_alpha_through_fullscreen_choice() {
    run_title_and_choice(true);
}

struct FallbackLog(std::sync::Mutex<Vec<String>>);

impl log::Log for FallbackLog {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record<'_>) {
        let text = format!("{}", record.args());
        if text.contains("falls back to the cpu kernel") {
            self.0.lock().unwrap().push(text);
        }
    }

    fn flush(&self) {}
}

fn run_title_and_choice(desktop: bool) {
    static FALLBACKS: std::sync::OnceLock<FallbackLog> = std::sync::OnceLock::new();
    let fallbacks = FALLBACKS.get_or_init(|| FallbackLog(std::sync::Mutex::new(Vec::new())));
    let _ = log::set_logger(fallbacks);
    log::set_max_level(log::LevelFilter::Warn);
    use euphoria_switch::display_flow::DisplayFlow;
    use euphoria_switch::horizon::pad::InputSnapshot;
    use yu_gfx::surface::command::SurfaceOp;
    use yu_vm::screen_state::ScreenKind;

    let _guard = serial_lock();
    state().lock().fence_done_times = u32::MAX;
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let game = yu_test_support::game_root(&repo);
    let save = repo.join(format!("target/yu-settings-hal-{}", std::process::id()));
    std::fs::create_dir(&save).unwrap();
    let ctx = if desktop {
        GpuContext::new(&DeviceOptions::default()).unwrap()
    } else {
        GpuContext::new(&DeviceOptions {
            backends: Some(wgpu::Backends::GL),
            instance: Some(instance().into_wgpu()),
            ..Default::default()
        })
        .unwrap()
    };
    let errors = std::sync::Arc::new(parking_lot::Mutex::new(Vec::new()));
    let captured = std::sync::Arc::clone(&errors);
    ctx.device
        .on_uncaptured_error(std::sync::Arc::new(move |error: wgpu::Error| {
            captured.lock().push(error.to_string());
        }));
    let mut engine = euphoria_switch::create_switch_engine(&game, &save, &ctx).unwrap();
    if !desktop {
        let renderer = engine.wgpu_renderer_mut().unwrap();
        let texture_store = renderer.gpu_budgets().texture_store;
        renderer.set_gpu_budgets(&yu_render::wgpu::GpuBudgets {
            texture_store,
            ..yu_render::wgpu::GpuBudgets::HORIZON
        });
    }
    let mut flow = DisplayFlow::new(1280, 720);
    let mut tick = |engine: &mut yu_engine::engine::Engine, buttons| {
        flow.apply_snapshot(
            InputSnapshot {
                buttons,
                axes: vec![],
                touch: None,
                touch2: None,
                quit: false,
                suspended: false,
            },
            (1280, 720),
            engine,
        );
        engine.tick().unwrap();
    };
    for _ in 0..600 {
        tick(&mut engine, vec![]);
    }
    for _ in 0..40 {
        engine.set_cursor(820, 405);
        engine.set_input("MOUSE_L", true);
        for _ in 0..3 {
            tick(&mut engine, vec![]);
        }
        engine.set_input("MOUSE_L", false);
        for _ in 0..10 {
            tick(&mut engine, vec![]);
        }
        if engine
            .last_frame()
            .is_some_and(|f| f.layers.iter().any(|l| l.id.display().contains("ES.TITLE.BTN.START")))
        {
            break;
        }
    }
    for _ in 0..120 {
        tick(&mut engine, vec![]);
    }
    let report = |engine: &yu_engine::engine::Engine, label| {
        {
            let g = state().lock();
            eprintln!(
                "{label}: blocks={} bytes={} dispatches={} readbacks={}",
                g.peak_blocks,
                g.peak_bytes,
                g.dispatches.len(),
                g.readbacks
            );
        }
        let mut histogram = block_histogram();
        histogram.sort_by_key(|bucket| std::cmp::Reverse(u64::from(bucket.size) * bucket.count as u64));
        eprintln!(
            "{label}: top blocks {}",
            histogram
                .iter()
                .take(10)
                .map(|bucket| format!("{}x{}@{}", bucket.count, bucket.size, bucket.kind))
                .collect::<Vec<_>>()
                .join(" ")
        );
        let hal = memory_stats();
        eprintln!(
            "{label}: hal image={}/{} buffer={}/{} code={}/{} command={}/{} mappings={} descriptors={}/{}",
            hal.image_blocks,
            hal.image_bytes,
            hal.buffer_blocks,
            hal.buffer_bytes,
            hal.code_blocks,
            hal.code_bytes,
            hal.command_blocks,
            hal.command_bytes,
            hal.gpu_mappings,
            hal.image_descriptors,
            hal.sampler_descriptors
        );
        if let Some(renderer) = engine.wgpu_renderer() {
            let memory = renderer.gpu_memory();
            let budgets = renderer.gpu_budgets();
            let audit = renderer.audit_bind_groups();
            if !audit.is_empty() {
                let holders = audit
                    .iter()
                    .take(6)
                    .map(|(id, cache)| format!("{id}@{cache}={:?}", renderer.texture_holders(*id)))
                    .collect::<Vec<_>>();
                eprintln!("{label}: audit offenders={} {holders:?}", audit.len());
            }
            let sink = renderer.surface_sink_stats();
            eprintln!(
                "{label}: memory={:?} budgets={:?} cpu={:?}",
                memory,
                budgets,
                renderer.cpu_memory()
            );
            if let Some(sink) = sink {
                let fallbacks = yu_render::wgpu::CpuFallback::ALL
                    .iter()
                    .enumerate()
                    .map(|(index, reason)| format!("{}={}", reason.name(), sink.cpu_fallbacks_by[index]))
                    .collect::<Vec<_>>()
                    .join(" ");
                eprintln!(
                    "{label}: sink cpu_fallbacks={} ({fallbacks}) budget_refusals={} pool created={} reused={} map_bytes={}",
                    sink.cpu_fallbacks,
                    sink.budget_refusals,
                    sink.pool_created,
                    sink.pool_reused,
                    sink.resample_map_bytes
                );
            }
        }
        if let Some(state) = engine.gfx_state() {
            let stats = state.surfaces.surface_stats();
            let mut cpu_kernels = 0u64;
            let mut total = 0u64;
            let mut lines = Vec::new();
            for kind in yu_gfx::SurfaceCommandKind::ALL {
                let index = kind.index();
                let calls = stats.kind_calls[index];
                let gpu = stats.kind_gpu[index];
                total += calls;
                cpu_kernels += calls.saturating_sub(gpu);
                if calls > 0 {
                    lines.push(format!(
                        "{}={}/{}gpu/{}us",
                        kind.name(),
                        calls,
                        gpu,
                        stats.kind_us[index]
                    ));
                }
            }
            eprintln!(
                "{label}: commands total={total} cpu_kernels={cpu_kernels} cpu_pixels={} {}",
                stats.cpu_pixels_bytes,
                lines.join(" ")
            );
        }
    };
    report(&engine, "title");
    tick(&mut engine, vec![(6, true)]);
    tick(&mut engine, vec![(6, false)]);
    for _ in 0..60 {
        tick(&mut engine, vec![]);
    }
    report(&engine, "settings");
    assert_eq!(
        engine.ui_screen_state().and_then(|s| s.overlay()),
        Some(ScreenKind::Config)
    );
    assert!(state().lock().peak_blocks < 600, "small UI images must share blocks");
    tick(&mut engine, vec![(1, true)]);
    tick(&mut engine, vec![(1, false)]);
    for _ in 0..60 {
        tick(&mut engine, vec![]);
    }
    assert_eq!(engine.ui_screen_state().and_then(|s| s.overlay()), None);
    assert!(yu_host::button::trigger_game_button(&mut engine, b"ES.TITLE.BTN.START"));
    let mut scaled = false;
    let mut message_draws = 0;
    let mut max_burst = 0;
    for index in 0..1500 {
        if index % 30 == 0 {
            engine.set_cursor(512, 450);
            engine.set_input("MOUSE_L", true);
        } else if index % 30 == 3 {
            engine.set_input("MOUSE_L", false);
        }
        tick(&mut engine, vec![]);
        let before = message_draws;
        for command in engine.gfx_state().unwrap().surfaces.surface_commands() {
            scaled |= command.op.kind() == yu_gfx::SurfaceCommandKind::Scale;
            if scaled
                && matches!(command.op, SurfaceOp::Text(_) | SurfaceOp::Glyph)
                && command.target.layer.display().contains("GAMEMAIN.TIP.MESW.")
            {
                message_draws += 1;
            }
        }
        max_burst = max_burst.max(message_draws - before);
    }
    report(&engine, "dialogue");
    let check_window = |engine: &yu_engine::engine::Engine, phase: &str| {
        let renderer = engine.wgpu_renderer().unwrap();
        for key in [b"cgsys/main/tip_meswindow".as_slice(), b"cgsys/main/tip_meswindow_back"] {
            assert!(renderer.textures().resident(key), "{phase}: missing window texture");
            assert!(renderer.textures().has_alpha_channel(key), "{phase}: lost window alpha");
        }
        if desktop {
            let (_, w, h, texture) = renderer.screen_target().unwrap();
            let rgba = yu_render::wgpu::readback::dump_texture(&ctx, texture, w, h).unwrap();
            let grey = rgba.chunks_exact(4).filter(|px| px[..3] == [128; 3]).count();
            eprintln!("{phase}: {grey} grey pixels");
            assert!(grey < (w * h / 10) as usize, "{phase}: grey panel covers the dialogue");
        }
    };
    let choice_visible = |engine: &yu_engine::engine::Engine| {
        engine.last_frame().is_some_and(|frame| {
            frame
                .layers
                .iter()
                .any(|layer| layer.visible && layer.alpha > 0 && layer.id.display().contains("ES.SEL.BTN.BAR="))
        })
    };
    check_window(&engine, "before choice");
    engine.set_input("KEY_CTRL", true);
    for _ in 0..600 {
        tick(&mut engine, vec![]);
        if choice_visible(&engine) {
            break;
        }
    }
    engine.set_input("KEY_CTRL", false);
    engine.set_cursor(512, 326);
    for _ in 0..30 {
        tick(&mut engine, vec![]);
    }
    assert!(choice_visible(&engine));
    check_window(&engine, "choice");
    engine.set_input("MOUSE_L", true);
    for _ in 0..3 {
        tick(&mut engine, vec![]);
    }
    engine.set_input("MOUSE_L", false);
    for _ in 0..170 {
        tick(&mut engine, vec![]);
    }
    assert!(!choice_visible(&engine));
    check_window(&engine, "after choice");
    if desktop {
        engine.restart().unwrap();
        for _ in 0..600 {
            tick(&mut engine, vec![]);
        }
        for _ in 0..40 {
            engine.set_cursor(820, 405);
            engine.set_input("MOUSE_L", true);
            for _ in 0..3 {
                tick(&mut engine, vec![]);
            }
            engine.set_input("MOUSE_L", false);
            for _ in 0..10 {
                tick(&mut engine, vec![]);
            }
            if engine
                .last_frame()
                .is_some_and(|f| f.layers.iter().any(|l| l.id.display().contains("ES.TITLE.BTN.START")))
            {
                break;
            }
        }
        for _ in 0..120 {
            tick(&mut engine, vec![]);
        }
        assert!(yu_host::button::trigger_game_button(&mut engine, b"ES.TITLE.BTN.START"));
        let mut window_visible = false;
        for index in 0..1500 {
            if index % 30 == 0 {
                engine.set_cursor(512, 450);
                engine.set_input("MOUSE_L", true);
            } else if index % 30 == 3 {
                engine.set_input("MOUSE_L", false);
            }
            tick(&mut engine, vec![]);
            if engine.last_frame().is_some_and(|f| {
                f.layers
                    .iter()
                    .any(|l| l.visible && l.alpha > 0 && l.id.display().contains("GAMEMAIN.TIP.MESW=0=1"))
            }) {
                window_visible = true;
                break;
            }
        }
        assert!(window_visible, "message window returns after restart");
        check_window(&engine, "after restart");
    }
    let mut reasons = std::collections::BTreeMap::new();
    for text in fallbacks.0.lock().unwrap().iter() {
        let head = text.split(" falls back").next().unwrap_or("").to_string();
        let code = text.rsplit(": ").next().unwrap_or("").to_string();
        *reasons.entry(format!("{head} => {code}")).or_insert(0u32) += 1;
    }
    eprintln!("sink fallback warnings: {reasons:?}");
    assert!(max_burst >= 80, "expected a multi-glyph dialogue burst: {max_burst}");
    assert!(
        state().lock().peak_blocks < 600,
        "dialogue must not accumulate text targets"
    );
    assert_eq!(engine.ui_screen_state().map(|s| s.base()), Some(ScreenKind::GameMain));
    assert!(message_draws >= 2, "expected message window draws after scaling");
    assert_eq!(errors.lock().first(), None, "wgpu validation during gameplay");
    assert!(engine.script_errors().is_empty(), "{:?}", engine.script_errors());
    assert!(!engine.lifecycle().is_terminal());
    drop(engine);
    drop(ctx);
    std::fs::remove_dir_all(save).unwrap();
    assert_no_leaks();
}

#[test]
fn gpu_text_layers_render_glyph_quads_through_the_hal() {
    let _guard = serial_lock();
    state().lock().fence_done_times = u32::MAX;
    let ctx = GpuContext::new(&DeviceOptions {
        backends: Some(wgpu::Backends::GL),
        instance: Some(instance().into_wgpu()),
        ..Default::default()
    })
    .unwrap();
    let (w, h) = (96u32, 48u32);
    let mut store = TextureStore::new(Box::new(MemSource::new()), vec![]);
    store.insert_rgba(b"window", w, h, [30, 40, 50, 255].repeat((w * h) as usize));
    let mut renderer = WgpuRenderer::new_with_context_and_tuning(
        store,
        ctx.clone(),
        RenderTuning {
            raster_simple_layers: true,
            exact_carry_relaxed: true,
            screen_prefix_reuse: true,
            ..Default::default()
        },
    )
    .unwrap();
    renderer.add_font_bytes(&euphoria_switch::host_fonts());
    let layer = Rc::new(Layer {
        id: LayerId::new("window"),
        texture: TextureRef::Asset(b"window".to_vec().into()),
        ..Layer::default()
    });
    let mut frame = CompositorFrame::new(1, Viewport::new(w, h));
    frame.passes.push(Pass {
        target: PassTarget::Screen,
        clear: Some(Clear::default_black()),
        ops: vec![Op::Layer(Rc::clone(&layer))],
    });
    frame.layers = vec![layer];
    frame.text_draws = vec![yu_gfx::TextDraw {
        target: LayerId::new("window"),
        bytes: yu_format::codec::encode_lossy("GPU 字库テスト"),
        x: 4,
        y: 4,
        style: yu_gfx::TextStyle {
            size_x: 16,
            size_y: 16,
            antialias: true,
            draw_mode: 1,
            ..yu_gfx::TextStyle::default()
        },
        set: 0,
        bno: None,
        image: None,
    }]
    .into();
    let out = renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(out.report.text_missing, 0, "{:?}", out.report.text_diags);
    assert!(out.report.text_glyphs >= 6);
    assert_eq!(out.stats.readback_bytes, 0);
    let first = out.stats.draw_calls;
    let again = renderer.render_frame_streaming(&frame).unwrap();
    assert!(again.stats.draw_calls < first, "cached text layers skip the glyph pass");
    drop(renderer);
    drop(ctx);
    assert_no_leaks();
}
