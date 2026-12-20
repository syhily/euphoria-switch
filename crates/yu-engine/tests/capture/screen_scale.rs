use std::sync::Arc;

use yu_format::Codec;
use yu_gfx::CompositorFrame;
use yu_render::soft::SoftRenderer;
use yu_render::soft::Surface;
use yu_render::soft::TextureStore;
use yu_test_support::repo_str;
use yu_vfs::MemSource;

use crate::blend_pixels::check_blend_pixels_file;
use crate::blend_pixels::check_blend_pixels_soft;
use crate::screen_crop::patch_frame;
use crate::screen_crop::patch_store;

#[test]
pub(super) fn soft_screen_blend_pixels() {
    check_blend_pixels_soft(|frame, store, pixels| {
        let _ = pixels;
        SoftRenderer::new(store).render_frame(frame).surface
    });
}

#[test]
pub(super) fn gpu_normal_mmx_matches_game_capture_within_fixed_pipeline_rounding() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    check_blend_pixels_file(
        repo_str!("/reverse/evidence/cpu_blend_capture_game.tsv"),
        Some(0),
        Some(true),
        Some(4),
        0,
        |frame, store, pixels| {
            let _ = pixels;
            yu_render::wgpu::WgpuRenderer::new_with_context(
                store,
                yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
            )
            .unwrap()
            .render_frame(frame)
            .unwrap()
            .surface
        },
    );
}

#[test]
pub(super) fn gpu_normal_pixel_does_not_leak_source_red() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let mut outputs = Vec::new();
    for red in [0, 255] {
        let pixels = Surface {
            width: 4,
            height: 1,
            rgba: [85, 128, 255, 0]
                .iter()
                .flat_map(|alpha| [red, 90, 90, *alpha])
                .collect(),
        };
        let frame = patch_frame(4, 1, b"patch", 0, 256, yu_gfx::FilterMode::Point);
        let screen = yu_render::wgpu::WgpuRenderer::new_with_context(
            patch_store(&pixels),
            yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
        )
        .unwrap()
        .render_frame(&frame)
        .unwrap()
        .surface;
        outputs.push((0..4).map(|x| screen.pixel(x, 0).unwrap()).collect::<Vec<_>>());
    }
    for (before, after) in outputs[0].iter().zip(&outputs[1]) {
        assert_eq!(&before[1..3], &after[1..3], "source red changed G/B");
    }
}

#[test]
pub(super) fn gpu_screen_blend_pixels() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let alphas = [0u8, 85, 128, 255];
    let pixels = Surface {
        width: 4,
        height: 1,
        rgba: alphas.map(|a| [180, 90, 90, a]).concat(),
    };
    for mode in 0..19i64 {
        for layer_alpha in [1i64, 85, 128, 200, 255, 256] {
            for flag7e in [false, true] {
                let file = b"patch.png";
                let encoded = crate::blend_pixels::png(4, 1, &pixels.rgba, flag7e);
                let frame = patch_frame(4, 1, file, mode, layer_alpha, yu_gfx::FilterMode::Point);
                let make_store = || {
                    let mut source = MemSource::new(Codec::Cp932);
                    source.insert(file, encoded.clone()).unwrap();
                    let mut store = TextureStore::new(Box::new(source), Codec::Cp932, Vec::new());
                    store.resolve(file).unwrap();
                    store
                };
                let expected = SoftRenderer::new(make_store()).render_frame(&frame).surface;
                let got = yu_render::wgpu::WgpuRenderer::new_with_context(
                    make_store(),
                    yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
                )
                .unwrap()
                .render_frame(&frame)
                .unwrap()
                .surface;
                assert_eq!(
                    got.rgba, expected.rgba,
                    "GPU vs soft mismatch MODE={mode} A={layer_alpha} flag7e={flag7e}: gpu={:?} soft={:?}",
                    got.rgba, expected.rgba
                );
            }
        }
    }
}

pub(super) fn check_scale_pixels(mut render: impl FnMut(&CompositorFrame, &Surface) -> Arc<Surface>) {
    use yu_gfx::FilterMode::Linear;
    use yu_gfx::FilterMode::Point;

    let ramp = |side, samples: &[u8]| Surface {
        width: side,
        height: side,
        rgba: samples.iter().flat_map(|&v| [v, 192 - v, 24, 255]).collect(),
    };
    let source = ramp(2, &[0, 64, 128, 192]);
    for (filter, expected) in [
        (
            Point,
            [0, 0, 64, 64, 0, 0, 64, 64, 128, 128, 192, 192, 128, 128, 192, 192],
        ),
        (
            Linear,
            [0, 16, 48, 64, 32, 48, 80, 96, 96, 112, 144, 160, 128, 144, 176, 192],
        ),
    ] {
        let frame = patch_frame(4, 4, b"patch", 0, 256, filter);
        let screen = render(&frame, &source);
        assert_eq!(*screen, ramp(4, &expected), "2x magnification: {filter:?}");
    }
    let source = ramp(4, &[0, 8, 24, 32, 16, 24, 40, 48, 48, 56, 72, 80, 64, 72, 88, 96]);
    let frame = patch_frame(2, 2, b"patch", 0, 256, Linear);
    assert_eq!(*render(&frame, &source), ramp(2, &[12, 36, 60, 84]), "2x minification");
}

#[test]
pub(super) fn soft_screen_scale_pixels() {
    check_scale_pixels(|frame, pixels| SoftRenderer::new(patch_store(pixels)).render_frame(frame).surface);
}

#[test]
pub(super) fn gpu_screen_scale_pixels() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    check_scale_pixels(|frame, pixels| {
        yu_render::wgpu::WgpuRenderer::new_with_context(
            patch_store(pixels),
            yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
        )
        .unwrap()
        .render_frame(frame)
        .unwrap()
        .surface
    });
}
