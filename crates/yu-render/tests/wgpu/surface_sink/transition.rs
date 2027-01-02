use yu_gfx::path::normalize;
use yu_render::core::TextureStore;
use yu_vfs::MemSource;

use crate::support::try_test_renderer_with;
use crate::surface_sink::copy_screen;
use crate::surface_sink::fractional_scene;
use crate::surface_sink::max_channel_delta;
use crate::surface_sink::paint;
use crate::surface_sink::scene;
use crate::surface_sink::transition;
use crate::surface_sink::transition_scene;

#[test]
fn gpu_sink_transitions_match_the_cpu_kernel() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    for (t2, set, set2, xy) in [
        (false, 0, 0, None),
        (false, 128, 0, None),
        (false, 200, 0, None),
        (false, 255, 0, None),
        (false, 128, 0, Some((1, 1))),
        (false, 77, 0, Some((-2, 0))),
        (true, 128, 256, Some((0, 0))),
        (true, 100, 200, Some((1, -1))),
        (true, 0, 200, Some((0, 0))),
        (true, 255, 200, Some((0, 0))),
    ] {
        let (cpu_state, _cpu_assets, cpu_keep) = transition_scene();
        let (gpu_state, _gpu_assets, gpu_keep) = transition_scene();
        assert!(yu_render::driver::FrameRenderer::install_surface_sink(
            &mut renderer,
            &gpu_state
        ));
        transition(&cpu_state, t2, set, set2, xy);
        transition(&gpu_state, t2, set, set2, xy);
        let out = normalize(b"OUT", None, false).path;
        let gpu_pixels = gpu_state.borrow().layer_surface(&out).unwrap().to_texture();
        let cpu_pixels = cpu_state.borrow().layer_surface(&out).unwrap().to_texture();
        assert_eq!(
            gpu_pixels.width, cpu_pixels.width,
            "t2={t2} set={set} set2={set2} xy={xy:?}"
        );
        assert_eq!(
            gpu_pixels.height, cpu_pixels.height,
            "t2={t2} set={set} set2={set2} xy={xy:?}"
        );
        assert_eq!(
            gpu_pixels.rgba, cpu_pixels.rgba,
            "t2={t2} set={set} set2={set2} xy={xy:?} matches the cpu kernel"
        );
        assert_eq!(
            gpu_state.borrow().tree.layer(&out).map(|l| l.alpha_aware),
            cpu_state.borrow().tree.layer(&out).map(|l| l.alpha_aware)
        );
        let stats = gpu_state.borrow().surfaces.surface_stats();
        let transition = yu_gfx::SurfaceCommandKind::Transition.index();
        assert_eq!(
            stats.kind_gpu[transition], 1,
            "t2={t2} set={set} set2={set2} xy={xy:?} ran on the sink"
        );
        assert_eq!(
            stats.kind_kernel_ns[transition], 0,
            "t2={t2} set={set} set2={set2} xy={xy:?} skipped the kernel"
        );
        drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
    }
}

#[test]
fn gpu_sink_composes_a_frozen_screen_on_the_gpu() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    let (cpu_state, _cpu_assets, cpu_keep) = scene();
    let (gpu_state, _gpu_assets, gpu_keep) = scene();
    assert!(yu_render::driver::FrameRenderer::install_surface_sink(
        &mut renderer,
        &gpu_state
    ));
    paint(&cpu_state);
    paint(&gpu_state);
    copy_screen(&cpu_state);
    let before = renderer.surface_sink_stats().expect("sink stats");
    copy_screen(&gpu_state);
    let after = renderer.surface_sink_stats().expect("sink stats");
    let s = normalize(b"S", None, false).path;
    let gpu_pixels = gpu_state.borrow().layer_surface(&s).unwrap().to_texture();
    let cpu_pixels = cpu_state.borrow().layer_surface(&s).unwrap().to_texture();
    assert_eq!((gpu_pixels.width, gpu_pixels.height), (4, 4));
    assert_eq!(
        gpu_pixels.rgba, cpu_pixels.rgba,
        "the frozen screen matches the cpu composite"
    );
    assert_eq!(
        after.composites.saturating_sub(before.composites),
        1,
        "the screen was composed on the sink"
    );
    assert_eq!(
        after.readbacks.saturating_sub(before.readbacks),
        0,
        "nothing was read back to compose it"
    );
    assert_eq!(renderer.pinned_groups(), 0, "no bind group outlives its texture");
    drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
    assert_eq!(
        renderer.pinned_groups(),
        0,
        "the composite's groups retire with the scene"
    );
}

#[test]
fn frozen_screen_matches_the_presented_frame_with_fractional_scaled_and_nested_layers() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    let (gpu_state, _gpu_assets, gpu_keep) = fractional_scene();
    let (cpu_state, _cpu_assets, cpu_keep) = fractional_scene();

    copy_screen(&cpu_state);
    assert!(
        cpu_state
            .borrow()
            .diag
            .diagnostics()
            .iter()
            .any(|diag| diag.detail.contains("was not frozen: child_not_executable")),
        "without a sink the cpu composite still refuses fractional positions: {:?}",
        cpu_state.borrow().diag.diagnostics()
    );

    assert!(yu_render::driver::FrameRenderer::install_surface_sink(
        &mut renderer,
        &gpu_state
    ));
    let before = renderer.surface_sink_stats().expect("sink stats");
    copy_screen(&gpu_state);
    let after = renderer.surface_sink_stats().expect("sink stats");
    assert!(
        gpu_state.borrow().diag.diagnostics().is_empty(),
        "the frame path froze the same screen: {:?}",
        gpu_state.borrow().diag.diagnostics()
    );
    assert_eq!(after.composites.saturating_sub(before.composites), 1);
    assert_eq!(after.readbacks.saturating_sub(before.readbacks), 0);
    assert_eq!(
        after.cpu_fallbacks.saturating_sub(before.cpu_fallbacks),
        0,
        "the whole copy stayed on the sink"
    );
    let s = normalize(b"S", None, false).path;
    let frozen = gpu_state.borrow().layer_surface(&s).unwrap().to_texture();
    assert_eq!((frozen.width, frozen.height), (4, 4));

    let frame = gpu_state.borrow().frame();
    renderer
        .render_frame_streaming(&frame)
        .expect("presenting the same frame");
    let presented = renderer.read_screen_now().expect("screen read");
    assert_eq!((presented.width, presented.height), (4, 4));
    assert!(
        max_channel_delta(&frozen.rgba, &presented.rgba) <= 2,
        "frozen {:02x?} presented {:02x?}",
        frozen.rgba,
        presented.rgba
    );
    assert_eq!(renderer.pinned_groups(), 0);
    drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
}
