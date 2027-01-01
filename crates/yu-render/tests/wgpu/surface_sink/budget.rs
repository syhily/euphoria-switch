use yu_gfx::path::normalize;
use yu_model::event::VmEvent;

use crate::support::try_test_renderer;
use crate::surface_sink::hd_paint;
use crate::surface_sink::hd_scene;
use crate::surface_sink::scene;
use crate::surface_sink::wide_merge;
use crate::surface_sink::wide_paint;
use crate::surface_sink::wide_scene;

#[test]
fn gpu_budgets_apply_to_every_holder() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let (gpu, _, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    let defaults = renderer.gpu_budgets();
    let cap = renderer.gpu_memory_cap();
    assert!(
        defaults.total() > 0 && cap >= defaults.total(),
        "{defaults:?} cap {cap}"
    );
    let fixed = cap - defaults.total();
    let budgets = yu_render::wgpu::GpuBudgets {
        targets: 8 * 1024 * 1024,
        renderer_surfaces: 4 * 1024 * 1024,
        sink_surfaces: 4 * 1024 * 1024,
        texture_store: 2 * 1024 * 1024,
        sink_inputs: 1024 * 1024,
        text_layers: 512 * 1024,
        glyph_atlas: 512 * 1024,
        idle_textures: 256 * 1024,
    };
    renderer.set_gpu_budgets(&budgets);
    assert_eq!(
        renderer.gpu_budgets(),
        budgets,
        "every holder reports the applied budget"
    );
    assert_eq!(
        renderer.gpu_memory_cap(),
        budgets.total() + fixed,
        "the cap follows the applied budgets"
    );
    assert_eq!(renderer.target_bytes().1, budgets.targets);
    assert_eq!(renderer.textures().budget_bytes(), budgets.texture_store);
    renderer.set_gpu_budget(0);
}

#[test]
fn sink_resident_bytes_stay_under_the_surface_budget() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let layers = 24usize;
    let one = 1280 * 720 * 4;
    renderer.set_surface_budget(Some(one * 4));
    let cpu = hd_scene(layers);
    let gpu = hd_scene(layers);
    assert!(
        yu_render::driver::FrameRenderer::install_surface_sink(&mut renderer, &gpu),
        "the wgpu renderer installs its command sink"
    );
    for index in 0..layers {
        hd_paint(&cpu, index);
        hd_paint(&gpu, index);
    }
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(
        stats.executed, 4,
        "four 720p versions fit the budget and the rest keep the cpu kernel"
    );
    assert!(
        stats.resident_bytes <= one * 4,
        "{} resident bytes",
        stats.resident_bytes
    );
    assert_eq!(stats.readback_failures, 0);
    for index in 0..layers {
        let path = normalize(format!("L{index}").as_bytes(), None, false).path;
        let cpu_pixels = cpu.borrow().layer_surface(&path).unwrap().to_texture().rgba;
        let gpu_pixels = gpu.borrow().layer_surface(&path).unwrap().to_texture().rgba;
        assert_eq!(cpu_pixels, gpu_pixels, "L{index}");
    }
}

#[test]
fn sink_input_uploads_stay_within_budget() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let (gpu, _gpu_keep) = wide_scene(40);
    let (cpu, _cpu_keep) = wide_scene(40);
    assert!(
        yu_render::driver::FrameRenderer::install_surface_sink(&mut renderer, &gpu),
        "the wgpu renderer installs its command sink"
    );
    for index in 0..40 {
        wide_paint(&cpu, index);
        wide_paint(&gpu, index);
    }
    let stats = renderer.surface_sink_stats().unwrap();
    let one = 1280 * 720 * 4;
    let budget = 128 * 1024 * 1024;
    assert_eq!(stats.executed, 40, "every paint ran on the gpu sink");
    assert!(
        stats.input_bytes <= budget && stats.input_bytes >= budget - one,
        "uploads trim to the budget: {}",
        stats.input_bytes
    );
    assert!(
        stats.submits > 0,
        "trimming submits the pending encoder before it frees uploads"
    );
    for index in [0, 20, 39] {
        let path = normalize(format!("L{index}").as_bytes(), None, false).path;
        let cpu_pixels = cpu.borrow().layer_surface(&path).unwrap().to_texture().rgba;
        let gpu_pixels = gpu.borrow().layer_surface(&path).unwrap().to_texture().rgba;
        assert_eq!(cpu_pixels, gpu_pixels, "L{index}");
    }
    wide_paint(&gpu, 0);
    let path = normalize(b"L0", None, false).path;
    let gpu_pixels = gpu.borrow().layer_surface(&path).unwrap().to_texture().rgba;
    wide_paint(&cpu, 0);
    let cpu_pixels = cpu.borrow().layer_surface(&path).unwrap().to_texture().rgba;
    assert_eq!(cpu_pixels, gpu_pixels, "an evicted upload is read again on demand");
    assert_eq!(renderer.surface_sink_stats().unwrap().readback_failures, 0);
}

#[test]
fn sink_input_uploads_live_for_one_tick_and_hot_sources_stay_cached() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let (gpu, _gpu_keep) = wide_scene(2);
    let (cpu, _cpu_keep) = wide_scene(2);
    assert!(
        yu_render::driver::FrameRenderer::install_surface_sink(&mut renderer, &gpu),
        "the wgpu renderer installs its command sink"
    );
    let one = 1280 * 720 * 4;
    let frame = |start: bool, frame: u64| {
        let event = if start {
            VmEvent::FrameStart { frame }
        } else {
            VmEvent::FrameEnd { frame }
        };
        gpu.borrow_mut().on_event(&event);
        cpu.borrow_mut().on_event(&event);
    };
    let stats = |renderer: &yu_render::wgpu::WgpuRenderer| renderer.surface_sink_stats().unwrap();

    frame(true, 1);
    wide_merge(&gpu);
    wide_merge(&cpu);
    assert_eq!(
        stats(&renderer).input_bytes,
        2 * one,
        "both cpu-pixel sources are uploaded for the tick"
    );
    frame(false, 1);
    assert_eq!(
        stats(&renderer).input_bytes,
        2 * one,
        "sources used this tick stay for reuse"
    );

    frame(true, 2);
    wide_merge(&gpu);
    wide_merge(&cpu);
    assert_eq!(
        stats(&renderer).upload_bytes,
        (2 * one) as u64,
        "the hot upper source is not uploaded again; the gpu destination is resident"
    );
    frame(false, 2);
    assert_eq!(
        stats(&renderer).input_bytes,
        one,
        "the source this tick did not use is released at flush"
    );

    frame(true, 3);
    wide_paint(&gpu, 1);
    wide_paint(&cpu, 1);
    frame(false, 3);
    assert_eq!(
        stats(&renderer).input_bytes,
        0,
        "an upload lives until the end of the tick that last used it"
    );

    frame(true, 4);
    wide_merge(&gpu);
    wide_merge(&cpu);
    assert_eq!(
        stats(&renderer).upload_bytes,
        (3 * one) as u64,
        "a released source is uploaded again on demand"
    );
    frame(false, 4);
    let path = normalize(b"L1", None, false).path;
    let cpu_pixels = cpu.borrow().layer_surface(&path).unwrap().to_texture().rgba;
    let gpu_pixels = gpu.borrow().layer_surface(&path).unwrap().to_texture().rgba;
    assert_eq!(cpu_pixels, gpu_pixels, "the merged destination matches the cpu twin");
    assert_eq!(stats(&renderer).readback_failures, 0);
}
