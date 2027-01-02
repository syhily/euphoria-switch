use std::rc::Rc;

use yu_gfx::SurfaceCommandKind as CommandKind;
use yu_gfx::path::normalize;
use yu_gfx::state::GfxState;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::core::TextureStore;
use yu_vfs::MemSource;

use crate::support::try_test_renderer_with;
use crate::surface_sink::SET;
use crate::surface_sink::arg;
use crate::surface_sink::call;
use crate::surface_sink::paint;
use crate::surface_sink::pattern;
use crate::surface_sink::scene;
use crate::surface_sink::table;
use crate::surface_sink::whole_repaint;

#[test]
fn gpu_sink_paint_matches_the_cpu_kernel_and_present_adopts_the_texture() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    let (cpu_state, cpu_assets, cpu_keep) = scene();
    let (gpu_state, gpu_assets, gpu_keep) = scene();
    assert!(
        yu_render::driver::FrameRenderer::install_surface_sink(&mut renderer, &gpu_state),
        "the wgpu renderer installs its command sink"
    );
    paint(&cpu_state);
    paint(&gpu_state);
    let cpu_version = cpu_state
        .borrow()
        .surfaces
        .surface_version(&normalize(b"T", None, false).path);
    let gpu_version = gpu_state
        .borrow()
        .surfaces
        .surface_version(&normalize(b"T", None, false).path);
    assert_eq!(cpu_version.map(|v| v.kind), Some(CommandKind::Filter));
    assert_eq!(gpu_version.map(|v| v.kind), Some(CommandKind::Filter));
    assert_eq!(renderer.surface_sink_stats().map(|s| s.readbacks), Some(0));
    assert_eq!(
        renderer.surface_sink_stats().map(|s| s.executed),
        Some(1),
        "the region paint executed on the gpu"
    );

    let t = normalize(b"T", None, false).path;
    let gpu_pixels = gpu_state.borrow().layer_surface(&t).unwrap().to_texture().rgba;
    let cpu_pixels = cpu_state.borrow().layer_surface(&t).unwrap().to_texture().rgba;
    assert_eq!(
        gpu_pixels, cpu_pixels,
        "the gpu paint equals the cpu kernel byte for byte"
    );
    let mut expected = pattern();
    for y in 1..=2 {
        for x in 1..=2 {
            expected[(y * 4 + x) * 4..(y * 4 + x) * 4 + 4].copy_from_slice(&[0, 0, 255, 255]);
        }
    }
    assert_eq!(gpu_pixels, expected);
    assert_eq!(
        renderer.surface_sink_stats().map(|s| s.readbacks),
        Some(1),
        "the first pixel read flushed and read back once"
    );
    gpu_state.borrow().layer_surface(&t).unwrap().to_texture();
    assert_eq!(renderer.surface_sink_stats().map(|s| s.readbacks), Some(1), "memoized");

    let mut cpu_renderer =
        crate::support::try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())).unwrap();
    cpu_renderer.textures_mut().set_resident_assets(cpu_assets);
    let cpu_frame = cpu_renderer.render_frame(&cpu_state.borrow().frame()).unwrap();
    let cpu_upload = cpu_renderer.render_phases().transfer.upload_bytes;
    assert_eq!(
        cpu_upload,
        2 * 64,
        "the cpu path uploads the painted pixels beside the shared plain asset"
    );

    renderer.textures_mut().set_resident_assets(gpu_assets);
    let gpu_frame = renderer.render_frame(&gpu_state.borrow().frame()).unwrap();
    assert_eq!(
        renderer.render_phases().transfer.upload_bytes + 64,
        cpu_upload,
        "present adopted the gpu texture instead of uploading it"
    );
    let surface = renderer.render_phases().surface;
    assert_eq!(surface.executed, 1, "the paint executed on the sink this frame");
    assert_eq!(surface.versions_created, 1);
    assert!(surface.command_apply_us > 0, "command apply time is recorded");
    assert!(
        surface.readback_bytes > 0 && surface.readback_us > 0,
        "the readback is timed"
    );
    assert!(surface.readback_p50_us > 0 && surface.readback_p95_us >= surface.readback_p50_us);
    assert_eq!(surface.flush_count, 0, "the readback submitted the tick itself");
    assert_eq!(
        gpu_frame.surface.rgba, cpu_frame.surface.rgba,
        "present is pixel-identical"
    );
    drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
}

#[test]
fn gpu_sink_alpha_paint_matches_the_cpu_kernel_and_its_alpha_flag() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    let (cpu_state, _cpu_assets, _cpu_keep) = scene();
    let (gpu_state, _gpu_assets, _gpu_keep) = scene();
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
    for state in [&cpu_state, &gpu_state] {
        state.borrow_mut().on_event(&VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CGACT".into(),
            args: vec![
                arg("ID", Value::Str(b"T".to_vec())),
                arg("RECTPAINT2", Value::Int(1)),
                arg("SET", Value::Int(0x80)),
                arg("X", Value::Int(0)),
                arg("Y", Value::Int(0)),
                arg("X2", Value::Int(3)),
                arg("Y2", Value::Int(3)),
            ],
            script: None,
            pc: None,
        });
        state.borrow_mut().on_event(&VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CGACT".into(),
            args: vec![
                arg("ID", Value::Str(b"T".to_vec())),
                arg("RECTPAINT3", Value::Int(1)),
                arg("SET", Value::Int(0x8000_0080)),
                arg("X", Value::Int(1)),
                arg("Y", Value::Int(1)),
                arg("X2", Value::Int(2)),
                arg("Y2", Value::Int(2)),
            ],
            script: None,
            pc: None,
        });
    }
    let t = normalize(b"T", None, false).path;
    let gpu_pixels = gpu_state.borrow().layer_surface(&t).unwrap().to_texture().rgba;
    let cpu_pixels = cpu_state.borrow().layer_surface(&t).unwrap().to_texture().rgba;
    assert_eq!(
        gpu_pixels, cpu_pixels,
        "the half-transparent paint equals the cpu kernel"
    );
    let mut expected = pattern();
    for i in 0..16 {
        expected[i * 4 + 3] = 0x80;
    }
    for y in 1..=2 {
        for x in 1..=2 {
            expected[(y * 4 + x) * 4..(y * 4 + x) * 4 + 4].copy_from_slice(&[0, 0, 128, 0x80]);
        }
    }
    assert_eq!(gpu_pixels, expected);
    assert_eq!(
        gpu_state.borrow().tree.layer(&t).map(|l| l.alpha_aware),
        cpu_state.borrow().tree.layer(&t).map(|l| l.alpha_aware),
        "the alpha-aware flag follows the cpu kernel rule"
    );
    assert_eq!(cpu_state.borrow().tree.layer(&t).map(|l| l.alpha_aware), Some(true));
    assert_eq!(
        renderer.surface_sink_stats().map(|s| (s.executed, s.readbacks)),
        Some((2, 1)),
        "the second paint reads the first gpu texture in place; only the final version reads back"
    );
}

#[test]
fn gpu_sink_whole_surface_repaint_matches_the_cpu_kernel() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    for set in [0x4080_1020u64 as i64, 0x7f80_40c0u64 as i64] {
        let (cpu_state, _cpu_assets, cpu_keep) = scene();
        let (gpu_state, _gpu_assets, gpu_keep) = scene();
        assert!(yu_render::driver::FrameRenderer::install_surface_sink(
            &mut renderer,
            &gpu_state
        ));
        whole_repaint(&cpu_state, set);
        whole_repaint(&gpu_state, set);
        let t = normalize(b"T", None, false).path;
        let gpu_pixels = gpu_state.borrow().layer_surface(&t).unwrap().to_texture();
        let cpu_pixels = cpu_state.borrow().layer_surface(&t).unwrap().to_texture();
        assert_eq!(gpu_pixels.rgba, cpu_pixels.rgba, "whole-surface RECTPAINT3 SET={set:x}");
        let stats = gpu_state.borrow().surfaces.surface_stats();
        assert_eq!(
            stats.kind_gpu[yu_gfx::SurfaceCommandKind::Paint.index()],
            1,
            "SET={set:x} ran on the sink"
        );
        drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
    }
}

#[test]
fn painting_a_fill_layer_runs_on_the_gpu() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    let (cpu_state, _cpu_assets, cpu_keep) = scene();
    let (gpu_state, gpu_assets, gpu_keep) = scene();
    assert!(yu_render::driver::FrameRenderer::install_surface_sink(
        &mut renderer,
        &gpu_state
    ));
    renderer.textures_mut().set_resident_assets(gpu_assets);
    let fill = normalize(b"N", None, false).path;
    let empty_file = |state: &Rc<std::cell::RefCell<GfxState>>| {
        state.borrow_mut().on_event(&call(
            1,
            "CG",
            vec![
                arg("CG", "ID", Value::Str(b"N".to_vec())),
                arg("CG", "FILE", Value::Str(b"".to_vec())),
                arg("CG", "Z", Value::Int(1)),
            ],
        ));
    };
    let paint_fill = |state: &Rc<std::cell::RefCell<GfxState>>| {
        state.borrow_mut().on_event(&call(
            1,
            "CGACT",
            vec![
                arg("CGACT", "ID", Value::Str(b"N".to_vec())),
                arg("CGACT", "RECTPAINT3", Value::Int(1)),
                arg("CGACT", "SET", Value::Int(SET)),
                arg("CGACT", "X", Value::Int(1)),
                arg("CGACT", "Y", Value::Int(1)),
                arg("CGACT", "X2", Value::Int(2)),
                arg("CGACT", "Y2", Value::Int(2)),
            ],
        ));
    };
    for state in [&cpu_state, &gpu_state] {
        empty_file(state);
    }
    for state in [&cpu_state, &gpu_state] {
        paint_fill(state);
    }
    let held = gpu_state.borrow().surfaces.surface_version(&fill).unwrap();
    let gpu_pixels = held.read_pixels(yu_gfx::HoldKind::Readback).unwrap();
    let cpu_pixels = cpu_state.borrow().layer_surface(&fill).unwrap().to_texture();
    assert_eq!(
        (gpu_pixels.get().width, gpu_pixels.get().height),
        (cpu_pixels.width, cpu_pixels.height)
    );
    assert_eq!(
        gpu_pixels.get().rgba,
        cpu_pixels.rgba,
        "the gpu paint over the fill equals the cpu kernel"
    );
    eprintln!(
        "DBG audit after fill paint: {:?} memory={:?}",
        renderer.audit_bind_groups(),
        renderer.gpu_memory()
    );
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(stats.executed, 1, "{stats:?}");
    assert_eq!(
        stats.upload_bytes, 0,
        "a fill base is cleared, never uploaded: {stats:?}"
    );
    assert_eq!(stats.cpu_fallbacks, 0, "{stats:?}");
    assert_eq!(stats.readback_failures, 0, "{stats:?}");
    drop((cpu_keep, gpu_keep));
}
