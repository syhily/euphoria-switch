use yu_gfx::path::normalize;
use yu_render::core::TextureStore;
use yu_vfs::MemSource;

use crate::support::try_test_renderer_with;
use crate::surface_sink::filter;
use crate::surface_sink::merge;
use crate::surface_sink::paint;
use crate::surface_sink::resize;
use crate::surface_sink::scene;

#[test]
fn gpu_sink_merge_matches_the_cpu_kernel() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    for (action, offset) in [
        ("MERGE", None),
        ("MERGE2", None),
        ("MERGE", Some((1, 2))),
        ("MERGE2", Some((-1, 1))),
    ] {
        let (cpu_state, _cpu_assets, cpu_keep) = scene();
        let (gpu_state, _gpu_assets, gpu_keep) = scene();
        assert!(yu_render::driver::FrameRenderer::install_surface_sink(
            &mut renderer,
            &gpu_state
        ));
        paint(&cpu_state);
        paint(&gpu_state);
        merge(&cpu_state, action, "T", "U", offset);
        merge(&gpu_state, action, "T", "U", offset);
        let u = normalize(b"U", None, false).path;
        let gpu_pixels = gpu_state.borrow().layer_surface(&u).unwrap().to_texture();
        let cpu_pixels = cpu_state.borrow().layer_surface(&u).unwrap().to_texture();
        assert_eq!(
            gpu_pixels.rgba, cpu_pixels.rgba,
            "{action} {offset:?} matches the cpu kernel"
        );
        assert_eq!(
            gpu_state.borrow().tree.layer(&u).map(|l| l.alpha_aware),
            cpu_state.borrow().tree.layer(&u).map(|l| l.alpha_aware)
        );
        drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
    }
}

#[test]
fn gpu_sink_filters_match_the_cpu_kernel() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    let cases: [(&str, Option<i64>, Option<i64>); 14] = [
        ("SEPIA", Some(128), None),
        ("MONO", Some(128), None),
        ("SAIDO", Some(200), None),
        ("AKARUSA", Some(128), None),
        ("MOSAIC", Some(4), None),
        ("HORIZONTAL", None, None),
        ("VERTICAL", None, None),
        ("REVERSE", None, None),
        ("RASTER", Some(8), Some(2)),
        ("RASTER2", Some(8), Some(2)),
        ("RASTER3", Some(6), Some(1)),
        ("BLUR", Some(2), None),
        ("BLUR2", Some(3), None),
        ("BLUR3", Some(3), None),
    ];
    for (action, set, set2) in cases {
        let (cpu_state, _cpu_assets, cpu_keep) = scene();
        let (gpu_state, _gpu_assets, gpu_keep) = scene();
        assert!(yu_render::driver::FrameRenderer::install_surface_sink(
            &mut renderer,
            &gpu_state
        ));
        paint(&cpu_state);
        paint(&gpu_state);
        filter(&cpu_state, action, set, set2);
        filter(&gpu_state, action, set, set2);
        let t = normalize(b"T", None, false).path;
        assert_eq!(
            renderer.surface_sink_stats().map(|s| s.executed),
            Some(2),
            "{action} executes on the gpu beside the paint"
        );
        let gpu_pixels = gpu_state.borrow().layer_surface(&t).unwrap().to_texture().rgba;
        let cpu_pixels = {
            let mut state = cpu_state.borrow_mut();
            state
                .layer_surface(&t)
                .map(|surface| surface.to_texture().rgba)
                .or_else(|| state.processed_layer_pixels(&t).map(|pixels| pixels.get().rgba.clone()))
                .unwrap_or_else(|| panic!("{action} keeps a cpu reference"))
        };
        assert_eq!(
            gpu_pixels, cpu_pixels,
            "{action} {set:?} {set2:?} matches the cpu kernel"
        );
        drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
    }
}

#[test]
fn gpu_sink_resize_matches_the_cpu_kernel() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    for (x, y, x2, y2) in [
        (1, 2, 3, 4),
        (-1, -1, 0, 0),
        (0, 0, -1, -1),
        (0, -3, 2, 0),
        (-3, -3, 0, 0),
    ] {
        let (cpu_state, _cpu_assets, cpu_keep) = scene();
        let (gpu_state, _gpu_assets, gpu_keep) = scene();
        assert!(yu_render::driver::FrameRenderer::install_surface_sink(
            &mut renderer,
            &gpu_state
        ));
        paint(&cpu_state);
        paint(&gpu_state);
        resize(&cpu_state, x, y, x2, y2);
        resize(&gpu_state, x, y, x2, y2);
        let t = normalize(b"T", None, false).path;
        let gpu_pixels = gpu_state.borrow().layer_surface(&t).unwrap().to_texture();
        let cpu_pixels = cpu_state.borrow().layer_surface(&t).unwrap().to_texture();
        assert_eq!(
            (gpu_pixels.width, gpu_pixels.height),
            (cpu_pixels.width, cpu_pixels.height),
            "{x} {y} {x2} {y2}"
        );
        assert_eq!(
            gpu_pixels.rgba, cpu_pixels.rgba,
            "resize {x} {y} {x2} {y2} matches the cpu kernel"
        );
        assert_eq!(
            gpu_state.borrow().layer_surface_size(&t),
            cpu_state.borrow().layer_surface_size(&t)
        );
        assert_eq!(
            gpu_state.borrow().tree.layer(&t).map(|l| l.alpha_aware),
            cpu_state.borrow().tree.layer(&t).map(|l| l.alpha_aware)
        );
        drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
    }
    assert_eq!(renderer.surface_sink_stats().map(|s| s.executed), Some(2));
}

#[test]
fn gpu_sink_transforms_and_rotation_match_the_cpu_kernel() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    let cases: [(&str, Option<i64>); 8] = [
        ("HORIZONTAL", None),
        ("VERTICAL", None),
        ("REVERSE", None),
        ("ROTATION", Some(90)),
        ("ROTATION", Some(180)),
        ("ROTATION", Some(270)),
        ("ROTATION", Some(45)),
        ("ROTATION", Some(-90)),
    ];
    for (action, set) in cases {
        let (cpu_state, _cpu_assets, cpu_keep) = scene();
        let (gpu_state, _gpu_assets, gpu_keep) = scene();
        assert!(yu_render::driver::FrameRenderer::install_surface_sink(
            &mut renderer,
            &gpu_state
        ));
        paint(&cpu_state);
        paint(&gpu_state);
        filter(&cpu_state, action, set, None);
        filter(&gpu_state, action, set, None);
        let t = normalize(b"T", None, false).path;
        let gpu_pixels = gpu_state.borrow().layer_surface(&t).unwrap().to_texture().rgba;
        let cpu_pixels = {
            let mut state = cpu_state.borrow_mut();
            state
                .layer_surface(&t)
                .map(|surface| surface.to_texture().rgba)
                .or_else(|| state.processed_layer_pixels(&t).map(|pixels| pixels.get().rgba.clone()))
                .unwrap_or_else(|| panic!("{action} keeps a cpu reference"))
        };
        assert_eq!(
            renderer.surface_sink_stats().map(|s| s.executed),
            Some(2),
            "{action} {set:?} runs on the gpu and matches the cpu kernel byte for byte"
        );
        assert_eq!(gpu_pixels, cpu_pixels, "{action} {set:?} matches the cpu kernel");
        drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
    }
}
