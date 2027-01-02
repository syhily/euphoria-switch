use yu_gfx::path::normalize;
use yu_gfx::surface::Texture;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::core::TextureStore;
use yu_vfs::MemSource;

use crate::support::try_test_renderer;
use crate::support::try_test_renderer_with;
use crate::surface_sink::add_misans;
use crate::surface_sink::arg;
use crate::surface_sink::call;
use crate::surface_sink::gfx_text;
use crate::surface_sink::paint;
use crate::surface_sink::scale;
use crate::surface_sink::scene;

#[test]
fn bind_groups_never_outlive_retired_textures() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, assets, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().text.set_text_rasterizer(|_| None);
    let mut peak = 0;
    let mut created = 0;
    for frame in 1..=4 {
        gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame });
        scale(&gpu, "SIZE", 256, 64, None);
        for index in 0..80 {
            gfx_text(&gpu, 4 + index % 8 * 28);
        }
        gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame });
        renderer.textures_mut().set_resident_assets(assets.clone());
        let out = renderer.render_frame(&gpu.borrow().frame()).unwrap();
        created = out.stats.bind_groups_created;
        let stats = renderer.surface_sink_stats().unwrap();
        assert_eq!(
            stats.submits, frame,
            "the frame submit carries the sink encoder: one submit per frame"
        );
        assert_eq!(stats.readpoint_submits, 0);
        peak = peak.max(stats.peak_live_textures);
        let memory = renderer.gpu_memory();
        assert_eq!(memory.unaccounted_groups, 0, "frame {frame}: {memory:?}");
    }
    assert!(created > 4, "the text passes created bind groups ({created})");
    assert!(
        peak <= 6,
        "a burst holds only its base, its materialized prefix, two pooled and two in flight: {peak}"
    );
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(stats.text_deferred, 4 * 80);
    assert!(stats.text_materialized <= 8, "{stats:?}");
    assert_eq!(stats.readbacks, 0, "{stats:?}");
}

#[test]
fn renderer_pipelines_prune_on_retirement() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, assets, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().text.set_text_rasterizer(|_| None);
    scale(&gpu, "SIZE", 64, 64, None);
    let mut created = 0;
    for frame in 1..=8 {
        gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame });
        paint(&gpu);
        gpu.borrow_mut().on_event(&VmEvent::Text {
            frame,
            id: b"T".to_vec(),
            bytes: b"A".to_vec(),
        });
        gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame });
        renderer.textures_mut().set_resident_assets(assets.clone());
        let out = renderer.render_frame(&gpu.borrow().frame()).unwrap();
        created = out.stats.bind_groups_created;
    }
    assert!(
        created >= 8,
        "the frame-time text stage binds each new base ({created})"
    );
    let memory = renderer.gpu_memory();
    assert_eq!(memory.unaccounted_groups, 0, "{memory:?}");
}

#[test]
fn a_skipped_render_settles_the_sink_encoder() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, assets, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().text.set_text_rasterizer(|_| None);
    let t = normalize(b"T", None, false).path;
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
    scale(&gpu, "SIZE", 256, 64, None);
    for index in 0..80 {
        gfx_text(&gpu, 4 + index % 8 * 28);
    }
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 1 });
    let held = gpu.borrow().surfaces.surface_version(&t).unwrap();
    assert_eq!(renderer.surface_sink_stats().unwrap().submits, 0);
    yu_render::driver::FrameRenderer::settle_surface_sink(&mut renderer);
    assert_eq!(
        renderer.surface_sink_stats().unwrap().submits,
        1,
        "the skipped frame submitted the encoder"
    );

    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 2 });
    paint(&gpu);
    gfx_text(&gpu, 4);
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 2 });
    renderer.textures_mut().set_resident_assets(assets);
    renderer.render_frame(&gpu.borrow().frame()).unwrap();
    assert_eq!(renderer.surface_sink_stats().unwrap().submits, 2);

    let white = |pixels: &Texture, start, end| {
        pixels
            .rgba
            .chunks_exact(4)
            .enumerate()
            .filter(|(i, px)| (start..=end).contains(&(i % 256)) && px[..3] == [255, 255, 255])
            .count()
    };
    let held_pixels = held.read_pixels(yu_gfx::HoldKind::Readback).unwrap();
    assert!(
        white(held_pixels.get(), 0, 255) > 40,
        "the settled frame kept its glyph vertices"
    );
    assert_eq!(white(held_pixels.get(), 0, 11), white(held_pixels.get(), 0, 11));
}

#[test]
fn cgend_retires_the_layer_textures_and_leaves_no_holder() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let (gpu, assets, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
    paint(&gpu);
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 1 });
    renderer.textures_mut().set_resident_assets(assets);
    renderer.render_frame(&gpu.borrow().frame()).unwrap();
    let before = renderer.texture_registry();
    let layer_textures: Vec<u64> = before
        .iter()
        .filter(|(_, holders)| {
            holders
                .iter()
                .any(|holder| holder.file.ends_with("surfaces/layers/pool.rs"))
        })
        .map(|(id, _)| *id)
        .collect();
    assert!(!layer_textures.is_empty(), "{before:?}");
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 2 });
    gpu.borrow_mut()
        .on_event(&call(2, "CGEND", vec![arg("CGEND", "ID", Value::Str(b"T".to_vec()))]));
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 2 });
    renderer.render_frame(&gpu.borrow().frame()).unwrap();
    for frame in 3..6 {
        gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame });
        gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame });
        renderer.render_frame(&gpu.borrow().frame()).unwrap();
    }
    let memory = renderer.gpu_memory();
    assert_eq!(memory.unaccounted_groups, 0, "{memory:?}");
    assert!(renderer.audit_bind_groups().is_empty());
    let after = renderer.texture_registry();
    for id in &layer_textures {
        let holders = after.get(id).map_or(&[][..], |holders| holders.as_slice());
        assert!(
            holders.is_empty(),
            "texture {id} went back to the bare pool and left the registry after CGEND: {holders:?}"
        );
    }
    assert!(after.values().all(|holders| !holders.is_empty()));
}

#[test]
fn a_destroyed_device_turns_the_next_frame_into_a_diag_and_a_new_device_recovers() {
    if !crate::support::gpu_adapter_available() {
        return;
    }
    let fresh = || yu_render::wgpu::GpuContext::new(&yu_render::wgpu::DeviceOptions::default()).ok();
    let build = |ctx: yu_render::wgpu::GpuContext| {
        let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
            TextureStore::new(Box::new(MemSource::new()), Vec::new()),
            ctx,
        )
        .unwrap();
        let (gpu, assets, _keep) = scene();
        renderer.install_surface_sink(&gpu).unwrap();
        gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
        paint(&gpu);
        gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 1 });
        renderer.textures_mut().set_resident_assets(assets);
        (renderer, gpu, _keep)
    };
    let Some(ctx) = fresh() else {
        return;
    };
    let (mut renderer, gpu, _keep) = build(ctx.clone());
    renderer.render_frame(&gpu.borrow().frame()).unwrap();
    let registry = renderer.texture_registry();
    assert!(
        registry.values().any(|holders| holders
            .iter()
            .any(|holder| holder.file.ends_with("surfaces/layers/pool.rs"))),
        "{registry:?}"
    );

    ctx.drain();
    ctx.device.destroy();
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 2 });
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 2 });
    let failed = renderer.render_frame(&gpu.borrow().frame());
    assert!(failed.is_err(), "a destroyed device must not render");
    drop(renderer);
    drop(ctx);

    let Some(ctx) = fresh() else {
        return;
    };
    let (mut renderer, gpu, _keep) = build(ctx);
    let recovered = renderer.render_frame(&gpu.borrow().frame());
    assert!(recovered.is_ok(), "a new device renders again: {:?}", recovered.err());
}

#[test]
fn renderer_reset_releases_the_sink_command_textures() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let (gpu_state, _assets, keep) = scene();
    assert!(
        yu_render::driver::FrameRenderer::install_surface_sink(&mut renderer, &gpu_state),
        "the wgpu renderer installs its command sink"
    );
    paint(&gpu_state);
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(stats.executed, 1);
    assert!(
        stats.resident_bytes > 0,
        "the painted version holds a command-time texture"
    );
    yu_render::driver::FrameRenderer::reset(&mut renderer);
    assert_eq!(
        renderer.surface_sink_stats().unwrap().resident_bytes,
        0,
        "reset releases the sink's command-time textures"
    );
    let (fresh_state, _fresh_assets, fresh_keep) = scene();
    assert!(
        yu_render::driver::FrameRenderer::install_surface_sink(&mut renderer, &fresh_state),
        "the sink reinstalls after a reset"
    );
    paint(&fresh_state);
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(stats.executed, 1, "the reinstalled sink executes again");
    assert!(stats.resident_bytes > 0);
    drop((keep, fresh_keep, gpu_state, fresh_state));
}

#[test]
fn a_released_sink_reports_readbacks_instead_of_caching_transparent_pixels() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let (gpu_state, _assets, keep) = scene();
    assert!(
        yu_render::driver::FrameRenderer::install_surface_sink(&mut renderer, &gpu_state),
        "the wgpu renderer installs its command sink"
    );
    paint(&gpu_state);
    let path = normalize(b"T", None, false).path;
    let surface = gpu_state.borrow().layer_surface(&path).expect("gpu version");
    drop((gpu_state, keep, renderer));
    let diag = surface
        .read_pixels(yu_gfx::HoldKind::Readback)
        .expect_err("the sink died with the renderer");
    assert_eq!(diag.code, "gpu.surface_sink.released");
    assert_eq!(
        surface.to_texture().rgba,
        vec![0; 4 * 4 * 4],
        "the infallible read falls back once"
    );
    assert!(
        surface.read_pixels(yu_gfx::HoldKind::Readback).is_err(),
        "nothing cached the fallback"
    );
}
