use yu_gfx::path::normalize;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::core::TextureStore;
use yu_vfs::MemSource;

use crate::support::try_test_renderer;
use crate::support::try_test_renderer_with;
use crate::surface_sink::arg;
use crate::surface_sink::call;
use crate::surface_sink::filter;
use crate::surface_sink::geometry_parity;
use crate::surface_sink::gpu_vs_cpu;
use crate::surface_sink::rotation;
use crate::surface_sink::scale;
use crate::surface_sink::scene;
use crate::surface_sink::size4;

#[test]
fn repeated_scales_and_transforms_keep_the_latest_background() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let (gpu, assets, _gpu_keep) = scene();
    let (cpu, _, _cpu_keep) = scene();
    renderer.textures_mut().set_resident_assets(assets);
    renderer.install_surface_sink(&gpu).unwrap();
    let t = normalize(b"T", None, false).path;
    let mut first_mismatch = None;
    for frame in 1..=48 {
        let scope = renderer
            .context()
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        for state in [&cpu, &gpu] {
            state.borrow_mut().on_event(&VmEvent::FrameStart { frame });
            scale(state, "SIZE", 8, 8, None);
            filter(state, "HORIZONTAL", None, None);
            scale(state, "SIZE", 4, 4, None);
            state.borrow_mut().on_event(&VmEvent::FrameEnd { frame });
        }
        renderer.render_frame(&gpu.borrow().frame()).unwrap();
        let actual = gpu
            .borrow()
            .surfaces
            .surface_version(&t)
            .unwrap()
            .read_pixels(yu_gfx::HoldKind::Readback)
            .unwrap();
        let expected = cpu
            .borrow()
            .surfaces
            .surface_version(&t)
            .unwrap()
            .read_pixels(yu_gfx::HoldKind::Readback)
            .unwrap();
        if let Some(error) = pollster::block_on(scope.pop()) {
            panic!("frame {frame}: {error}");
        }
        if actual.get().rgba != expected.get().rgba {
            first_mismatch.get_or_insert(frame);
        }
    }
    assert_eq!(first_mismatch, None, "first frame with a stale background");
    assert!(renderer.surface_sink_stats().unwrap().retired > 0);
}

#[test]
fn gpu_sink_scale_matches_the_cpu_kernel() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    gpu_vs_cpu(&mut renderer, "SIZE2", 8, 8, None);
    gpu_vs_cpu(&mut renderer, "SIZE2", 3, 5, None);
    gpu_vs_cpu(&mut renderer, "SIZE2", 6, 4, Some([1, 1, 3, 3]));
    gpu_vs_cpu(&mut renderer, "SIZE", 8, 8, None);
    gpu_vs_cpu(&mut renderer, "SIZE", 3, 5, None);
    gpu_vs_cpu(&mut renderer, "SIZE", 6, 4, Some([0, 1, 2, 3]));
}

#[test]
fn gpu_sink_size4_matches_the_cpu_kernel() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    geometry_parity(&mut renderer, |state| size4(state, 4, 2, 2, None));
    geometry_parity(&mut renderer, |state| size4(state, 4, 1, 2, None));
    geometry_parity(&mut renderer, |state| size4(state, 1, 4, 4, Some([0, 0, 3, 3])));
    geometry_parity(&mut renderer, |state| size4(state, 1, 3, 3, Some([1, 1, 3, 3])));
    geometry_parity(&mut renderer, |state| size4(state, 4, 4, 4, None));
}

#[test]
fn gpu_sink_rotation_matches_the_cpu_kernel() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    for degrees in [0, 90, 180, 270, 45, 30, 200, 1] {
        geometry_parity(&mut renderer, |state| rotation(state, degrees));
    }
}

#[test]
fn resample_tables_are_per_axis() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let (gpu, assets, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    renderer.textures_mut().set_resident_assets(assets);
    let size = |frame: u64, layer: &str, sx: i64, sy: i64| {
        gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame });
        gpu.borrow_mut().on_event(&call(
            frame,
            "CGACT",
            vec![
                arg("CGACT", "ID", Value::Str(layer.as_bytes().to_vec())),
                arg("CGACT", "SIZE", Value::Int(1)),
                arg("CGACT", "SX", Value::Int(sx)),
                arg("CGACT", "SY", Value::Int(sy)),
            ],
        ));
        gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame });
        let path = normalize(layer.as_bytes(), None, false).path;
        let held = gpu.borrow().surfaces.surface_version(&path).unwrap();
        assert_eq!(
            held.read_pixels(yu_gfx::HoldKind::Readback).unwrap().get().width as i64,
            sx
        );
    };
    let stats = |renderer: &mut yu_render::wgpu::WgpuRenderer| renderer.surface_sink_stats().unwrap();
    size(1, "T", 64, 64);
    let first = stats(&mut renderer);
    assert_eq!(first.resample_map_bytes, (64 + 64) * 8, "{first:?}");
    size(2, "T", 64, 64);
    let again = stats(&mut renderer);
    assert_eq!((again.pool_created, again.pool_reused), (2, 0), "{again:?}");
    size(5, "T", 128, 48);
    let wide = stats(&mut renderer);
    assert_eq!(wide.resample_map_bytes, (128 + 48) * 8, "{wide:?}");
    assert_eq!(wide.readback_failures, 0);
    assert_eq!(wide.cpu_fallbacks, 0, "no scale falls back: {wide:?}");
    assert_eq!(wide.cpu_fallbacks_by, [0; 5], "{wide:?}");
}
