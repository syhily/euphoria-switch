use std::rc::Rc;

use yu_gfx::Pixels;
use yu_gfx::SurfaceCommandKind as CommandKind;
use yu_gfx::path::normalize;
use yu_gfx::surface::Texture;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::core::TextureStore;
use yu_vfs::MemSource;

use crate::support::try_test_renderer;
use crate::support::try_test_renderer_with;
use crate::surface_sink::add_misans;
use crate::surface_sink::arg;
use crate::surface_sink::call;
use crate::surface_sink::filter;
use crate::surface_sink::gfx_text;
use crate::surface_sink::scale;
use crate::surface_sink::scene;
use crate::surface_sink::table;

#[test]
fn replacing_dialogue_text_preserves_the_previous_scaled_background() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, _, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().text.set_text_rasterizer(|_| None);
    let t = normalize(b"T", None, false).path;
    let draw = |file: &[u8]| {
        gpu.borrow_mut().on_event(&call(
            1,
            "CG",
            vec![
                arg("CG", "ID", Value::Str(b"T".to_vec())),
                arg("CG", "FILE", Value::Str(file.to_vec())),
                arg("CG", "Z", Value::Int(1)),
            ],
        ));
        scale(&gpu, "SIZE", 64, 64, None);
        gpu.borrow_mut().on_event(&call(
            1,
            "CGACT",
            vec![
                arg("CGACT", "ID", Value::Str(b"T".to_vec())),
                arg("CGACT", "TEXT", Value::Int(1)),
                arg("CGACT", "SETSTR", Value::Str(b"A".to_vec())),
                arg("CGACT", "X", Value::Int(4)),
                arg("CGACT", "Y", Value::Int(4)),
            ],
        ));
        gpu.borrow().surfaces.surface_version(&t).unwrap()
    };
    let first = draw(b"t.png");
    let second = draw(b"u.png");
    assert_eq!(renderer.surface_sink_stats().unwrap().executed, 4);
    assert_eq!(
        &first.read_pixels(yu_gfx::HoldKind::Readback).unwrap().get().rgba[..4],
        &[0, 255, 0, 255]
    );
    assert_eq!(
        &second.read_pixels(yu_gfx::HoldKind::Readback).unwrap().get().rgba[..4],
        &[255, 0, 255, 255]
    );
}

#[test]
fn dialogue_burst_materializes_only_observed_text_versions() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, _, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().text.set_text_rasterizer(|_| None);
    let t = normalize(b"T", None, false).path;
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
    scale(&gpu, "SIZE", 256, 64, None);
    let draw = |x| {
        gpu.borrow_mut().on_event(&call(
            1,
            "CGACT",
            vec![
                arg("CGACT", "ID", Value::Str(b"T".to_vec())),
                arg("CGACT", "TEXT", Value::Int(1)),
                arg("CGACT", "SETSTR", Value::Str(b"A".to_vec())),
                arg("CGACT", "X", Value::Int(x)),
                arg("CGACT", "Y", Value::Int(4)),
            ],
        ));
    };
    draw(4);
    let first = gpu.borrow().surfaces.surface_version(&t).unwrap();
    for index in 0..79 {
        draw(64 + index % 5 * 32);
    }
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 1 });
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(
        (stats.executed, stats.readbacks, stats.submits),
        (81, 0, 0),
        "the flush hands the encoder to the next submit instead of submitting on its own"
    );
    assert_eq!(stats.flushes, 1);
    assert!(stats.resident_bytes <= 3 * 256 * 64 * 4, "{stats:?}");
    let last = gpu
        .borrow()
        .surfaces
        .surface_version(&t)
        .unwrap()
        .read_pixels(yu_gfx::HoldKind::Readback)
        .unwrap();
    let first = first.read_pixels(yu_gfx::HoldKind::Readback).unwrap();
    assert_eq!(
        renderer.surface_sink_stats().unwrap().submits,
        1,
        "the read point submitted the pending encoder"
    );
    let white = |pixels: &Pixels, start, end| {
        pixels
            .get()
            .rgba
            .chunks_exact(4)
            .enumerate()
            .filter(|(i, px)| (start..end).contains(&(i % 256)) && px[..3] == [255, 255, 255])
            .count()
    };
    assert!(white(&first, 0, 64) > 0);
    assert_eq!(white(&first, 64, 256), 0);
    assert!(white(&last, 64, 256) > 0);

    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 2 });
    draw(4);
    let mid = gpu
        .borrow()
        .surfaces
        .surface_version(&t)
        .unwrap()
        .read_pixels(yu_gfx::HoldKind::Readback)
        .unwrap();
    draw(220);
    filter(&gpu, "HORIZONTAL", None, None);
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 2 });
    assert_eq!(renderer.surface_sink_stats().unwrap().readbacks, 3);
    let mirrored = gpu
        .borrow()
        .surfaces
        .surface_version(&t)
        .unwrap()
        .read_pixels(yu_gfx::HoldKind::Readback)
        .unwrap();
    assert_eq!(white(&mid, 220, 256), 0);
    assert!(white(&mirrored, 0, 36) > 0);

    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 3 });
    renderer.set_surface_budget(Some(1));
    draw(112);
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 3 });
    let fallback = gpu
        .borrow()
        .surfaces
        .surface_version(&t)
        .unwrap()
        .read_pixels(yu_gfx::HoldKind::Readback)
        .unwrap();
    assert_ne!(fallback.get().rgba, mirrored.get().rgba);
    assert_eq!(renderer.surface_sink_stats().unwrap().readback_failures, 0);
}

#[test]
fn empty_text_draw_publishes_alias_without_readback() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, _, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().text.set_text_rasterizer(|_| None);
    let t = normalize(b"T", None, false).path;
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
    scale(&gpu, "SIZE", 64, 64, None);
    let before = gpu.borrow().surfaces.surface_version(&t).unwrap();
    gfx_text(&gpu, 1000);
    let after = gpu.borrow().surfaces.surface_version(&t).unwrap();
    assert_ne!(before.id, after.id, "the empty draw still publishes a version");
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!((stats.executed, stats.readbacks), (2, 0), "{stats:?}");
    assert_eq!(
        before.read_pixels(yu_gfx::HoldKind::Readback).unwrap().get().rgba,
        after.read_pixels(yu_gfx::HoldKind::Readback).unwrap().get().rgba
    );
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 1 });
    assert_eq!(
        renderer.surface_sink_stats().unwrap().readbacks,
        1,
        "only the two explicit reads"
    );
}

#[test]
fn observed_text_prefixes_stay_independent() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, _, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().text.set_text_rasterizer(|_| None);
    let t = normalize(b"T", None, false).path;
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
    scale(&gpu, "SIZE", 256, 64, None);
    gfx_text(&gpu, 4);
    let first = gpu.borrow().surfaces.surface_version(&t).unwrap();
    let first_pixels = first.read_pixels(yu_gfx::HoldKind::Readback).unwrap();
    for index in 0..79 {
        gfx_text(&gpu, 64 + index % 5 * 32);
    }
    let last = gpu.borrow().surfaces.surface_version(&t).unwrap();
    let last_pixels = last.read_pixels(yu_gfx::HoldKind::Readback).unwrap();
    let white = |pixels: &Pixels, start, end| {
        pixels
            .get()
            .rgba
            .chunks_exact(4)
            .enumerate()
            .filter(|(i, px)| (start..=end).contains(&(i % 256)) && px[..3] == [255, 255, 255])
            .count()
    };
    assert!(white(&first_pixels, 0, 63) > 0, "the first prefix holds its glyph");
    assert_eq!(
        white(&first_pixels, 64, 256),
        0,
        "the first prefix holds nothing of the later draws"
    );
    assert!(
        white(&last_pixels, 64, 256) > 0,
        "the last prefix holds the later glyphs"
    );
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 1 });
    let current = gpu
        .borrow()
        .surfaces
        .surface_version(&t)
        .unwrap()
        .read_pixels(yu_gfx::HoldKind::Readback)
        .unwrap();
    assert_eq!(
        current.get().rgba,
        last_pixels.get().rgba,
        "the layer keeps the last prefix"
    );
    assert_eq!(
        first.read_pixels(yu_gfx::HoldKind::Readback).unwrap().get().rgba,
        first_pixels.get().rgba
    );
}

#[test]
fn frame_end_materializes_only_live_text_prefixes() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, _, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().text.set_text_rasterizer(|_| None);
    let t = normalize(b"T", None, false).path;
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
    scale(&gpu, "SIZE", 256, 64, None);
    for index in 0..80 {
        gfx_text(&gpu, 4 + index % 8 * 28);
    }
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 1 });
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(
        (stats.text_deferred, stats.text_materialized),
        (80, 1),
        "only the current prefix survives FrameEnd: {stats:?}"
    );

    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 2 });
    scale(&gpu, "SIZE", 256, 64, None);
    gfx_text(&gpu, 4);
    let held = gpu.borrow().surfaces.surface_version(&t).unwrap();
    for index in 0..79 {
        gfx_text(&gpu, 12 + index % 8 * 28);
    }
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 2 });
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(
        (stats.text_deferred, stats.text_materialized),
        (160, 3),
        "an externally held prefix materializes beside the current one: {stats:?}"
    );
    drop(held);
}

#[test]
fn atlas_retirement_releases_the_sink_bind_groups() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, assets, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().text.set_text_rasterizer(|_| None);
    let t = normalize(b"T", None, false).path;
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
    scale(&gpu, "SIZE", 64, 64, None);
    gfx_text(&gpu, 4);
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 1 });
    let held = gpu.borrow().surfaces.surface_version(&t).unwrap();
    assert_eq!(held.read_pixels(yu_gfx::HoldKind::Readback).unwrap().get().width, 64);
    renderer.textures_mut().set_resident_assets(assets);
    let registry = renderer.texture_registry();
    assert!(
        registry
            .values()
            .any(|holders| holders.iter().any(|holder| holder.file.contains("/surface_sink/"))),
        "{registry:?}"
    );
    assert_eq!(renderer.gpu_memory().unaccounted_groups, 0);
    let mut peak_parked = 0;
    let mut retired_at = None;
    for frame in 2..140 {
        gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame });
        gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame });
        renderer.render_frame(&gpu.borrow().frame()).unwrap();
        let parked = renderer.texture_census().parked;
        if parked > peak_parked {
            peak_parked = parked;
        } else if parked < peak_parked {
            retired_at = Some(frame);
            break;
        }
    }
    let retired_at = retired_at.expect("idle atlas pages retire");
    assert!(
        renderer.texture_census().parked < peak_parked,
        "idle atlas pages retired"
    );
    assert_eq!(
        renderer.pinned_groups(),
        0,
        "the frame submit forgot the sink groups of the retired pages: {:?}",
        renderer.audit_bind_groups()
    );
    gfx_text(&gpu, 4);
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: retired_at });
    assert_eq!(
        renderer.gpu_memory().unaccounted_groups,
        0,
        "the sink submit forgot them"
    );
    assert!(renderer.audit_bind_groups().is_empty());
}

#[test]
fn gpu_sink_paints_text_into_the_layer_version() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (cpu_state, _cpu_assets, cpu_keep) = scene();
    let (gpu_state, gpu_assets, gpu_keep) = scene();
    assert!(yu_render::driver::FrameRenderer::install_surface_sink(
        &mut renderer,
        &gpu_state
    ));
    let arg = |name: &str, v: Value| {
        ArgValue::new(
            table()
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == name)
                .unwrap() as u8,
            v,
        )
    };
    for (name, state) in [("cpu", &cpu_state), ("gpu", &gpu_state)] {
        let assets = state.borrow().assets.resident_assets();
        let texture = Pixels::new(Texture {
            width: 64,
            height: 64,
            rgba: vec![0; 64 * 64 * 4],
        });
        assets.publish(Rc::from(&b"big.png"[..]), &texture);
        state.borrow_mut().assets.set_resident_assets(assets);
        let cg_arg = |n: &str, v: Value| {
            ArgValue::new(
                table().params("CG").unwrap().iter().position(|p| p.name == n).unwrap() as u8,
                v,
            )
        };
        state.borrow_mut().on_event(&VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CG".into(),
            args: vec![
                cg_arg("ID", Value::Str(format!("{name}big").into_bytes())),
                cg_arg("FILE", Value::Str(b"big.png".to_vec())),
                cg_arg("Z", Value::Int(3)),
            ],
            script: None,
            pc: None,
        });
        state.borrow_mut().text.set_text_rasterizer(|_| None);
        state.borrow_mut().on_event(&VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CGACT".into(),
            args: vec![
                arg("ID", Value::Str(format!("{name}big").into_bytes())),
                arg("TEXT", Value::Int(1)),
                arg("SETSTR", Value::Str("A".as_bytes().to_vec())),
                arg("X", Value::Int(4)),
                arg("Y", Value::Int(4)),
            ],
            script: None,
            pc: None,
        });
    }
    let u = normalize(b"gpubig", None, false).path;
    assert_eq!(
        cpu_state.borrow().frame().text_draws.len(),
        1,
        "without a sink the draw waits for the frame-time text stage"
    );
    let _ = &cpu_keep;
    let version = gpu_state
        .borrow()
        .surfaces
        .surface_version(&u)
        .expect("gpu text version");
    assert_eq!(version.kind, CommandKind::Paint);
    assert!(
        gpu_state.borrow().frame().text_draws.is_empty(),
        "the gpu draw leaves nothing for the frame-time stage"
    );
    let pixels = version.pixels(yu_gfx::HoldKind::LiveSurface);
    let text_pixels = pixels
        .get()
        .rgba
        .chunks_exact(4)
        .filter(|px| px[1] > 200 && px[2] > 200)
        .count();
    assert!(
        text_pixels > 20,
        "the glyph coverage lands in the version: {text_pixels} text pixels"
    );
    assert_eq!(
        renderer.surface_sink_stats().map(|s| (s.executed, s.readbacks)),
        Some((1, 1))
    );

    renderer.textures_mut().set_resident_assets(gpu_assets);
    renderer.render_frame(&gpu_state.borrow().frame()).unwrap();
    assert_eq!(
        renderer.render_phases().transfer.upload_bytes,
        2 * 64,
        "present adopts the text version; only the two plain 4x4 assets upload"
    );
    drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
}
