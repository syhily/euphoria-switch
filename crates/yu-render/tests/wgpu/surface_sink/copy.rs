use yu_gfx::path::normalize;
use yu_render::core::TextureStore;
use yu_vfs::MemSource;

use crate::support::try_test_renderer_with;
use crate::surface_sink::paint;
use crate::surface_sink::pattern;
use crate::surface_sink::scene;

#[test]
fn gpu_sink_copies_a_gpu_painted_source_without_touching_the_cpu() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    let (cpu_state, cpu_assets, cpu_keep) = scene();
    let (gpu_state, gpu_assets, gpu_keep) = scene();
    assert!(yu_render::driver::FrameRenderer::install_surface_sink(
        &mut renderer,
        &gpu_state
    ));
    paint(&cpu_state);
    paint(&gpu_state);
    let (t, c) = (normalize(b"T", None, false).path, normalize(b"C", None, false).path);
    for state in [&cpu_state, &gpu_state] {
        state.borrow_mut().cgact_copy(
            yu_gfx::op::CopyKind::Copy2,
            &t,
            &c,
            yu_gfx::state::CopyOffsetPair {
                x: Some(1.0),
                y: Some(0.0),
                x2: Some(3.0),
                y2: Some(1.0),
            },
        );
    }
    let gpu_pixels = gpu_state.borrow().layer_surface(&c).unwrap().to_texture().rgba;
    let cpu_pixels = cpu_state.borrow().layer_surface(&c).unwrap().to_texture().rgba;
    assert_eq!(gpu_pixels, cpu_pixels, "the gpu crop equals the cpu copy kernel");
    let mut expected = Vec::new();
    for y in 0..=1 {
        for x in 1..=3 {
            let px = if (1..=2).contains(&x) && y == 1 {
                [0, 0, 255, 255]
            } else {
                let i = (y * 4 + x) * 4;
                pattern()[i..i + 4].try_into().unwrap()
            };
            expected.extend_from_slice(&px);
        }
    }
    assert_eq!(gpu_pixels, expected);
    assert_eq!(
        renderer
            .surface_sink_stats()
            .map(|s| (s.executed, s.upload_bytes, s.readbacks)),
        Some((2, 64, 1)),
        "the copy reads the painted texture in place; one upload for the asset and one readback for the result"
    );

    let mut cpu_renderer =
        crate::support::try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())).unwrap();
    cpu_renderer.textures_mut().set_resident_assets(cpu_assets);
    let cpu_frame = cpu_renderer.render_frame(&cpu_state.borrow().frame()).unwrap();
    let cpu_upload = cpu_renderer.render_phases().transfer.upload_bytes;
    renderer.textures_mut().set_resident_assets(gpu_assets);
    let gpu_frame = renderer.render_frame(&gpu_state.borrow().frame()).unwrap();
    assert_eq!(
        renderer.render_phases().transfer.upload_bytes + 64,
        cpu_upload,
        "present adopts both gpu textures"
    );
    assert_eq!(gpu_frame.surface.rgba, cpu_frame.surface.rgba);
    drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
}
