use yu_gfx::path::normalize;
use yu_model::event::VmEvent;
use yu_model::value::Value;

use crate::support::try_test_renderer;
use crate::surface_sink::add_misans;
use crate::surface_sink::arg;
use crate::surface_sink::call;
use crate::surface_sink::gfx_text;
use crate::surface_sink::pattern;
use crate::surface_sink::scale;
use crate::surface_sink::scene;

#[test]
fn pixel_queries_read_a_block_of_gpu_versions() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, _, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().text.set_text_rasterizer(|_| None);
    let t = normalize(b"T", None, false).path;
    let u = normalize(b"U", None, false).path;
    let source_pixel =
        |x: usize, y: usize| -> [u8; 4] { pattern()[((y / 32 * 4 + x / 64) * 4)..][..4].try_into().unwrap() };
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
    scale(&gpu, "SIZE", 256, 128, None);
    let scaled = gpu.borrow().surfaces.surface_version(&t).unwrap();
    assert_eq!(scaled.content.read_pixel(20, 20), Some(Ok(source_pixel(20, 20))));
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!((stats.readbacks, stats.readback_bytes), (1, 32 * 32 * 4), "{stats:?}");
    assert_eq!(scaled.content.read_pixel(31, 31), Some(Ok(source_pixel(31, 31))));
    assert_eq!(
        renderer.surface_sink_stats().unwrap().readbacks,
        1,
        "the same block is memoized"
    );
    assert_eq!(
        scaled.content.read_pixel(40, 40),
        None,
        "a second block on the same version falls back to one full read"
    );
    assert_eq!(scaled.content.pixel(40, 40), Some(source_pixel(40, 40)));
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(stats.readbacks, 2, "{stats:?}");
    assert!(
        stats.readback_bytes > 256 * 128 * 4,
        "the full read replaced per-block syncs"
    );
    assert_eq!(
        scaled.content.read_pixel(90, 70),
        None,
        "a fully read version answers from cpu pixels"
    );
    assert_eq!(scaled.content.pixel(90, 70), Some(source_pixel(90, 70)));
    assert_eq!(renderer.surface_sink_stats().unwrap().readbacks, 2);
    let full = scaled.read_pixels(yu_gfx::HoldKind::Readback).unwrap();
    assert_eq!(full.get().pixel(20, 20), Some(source_pixel(20, 20)));
    assert_eq!(
        renderer.surface_sink_stats().unwrap().readbacks,
        2,
        "the full read is memoized"
    );

    let before = renderer.surface_sink_stats().unwrap();
    gpu.borrow_mut().on_event(&call(
        1,
        "CGACT",
        vec![
            arg("CGACT", "ID", Value::Str(b"U".to_vec())),
            arg("CGACT", "SIZE", Value::Int(1)),
            arg("CGACT", "SX", Value::Int(64)),
            arg("CGACT", "SY", Value::Int(64)),
        ],
    ));
    let small = gpu.borrow().surfaces.surface_version(&u).unwrap();
    assert_eq!(
        small.content.read_pixel(5, 5),
        None,
        "a small texture reads once in full instead of by block"
    );
    assert_eq!(small.content.pixel(5, 5), Some([255, 0, 255, 255]));
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(
        (stats.readbacks, stats.readback_bytes),
        (before.readbacks + 1, before.readback_bytes + 64 * 64 * 4),
        "{stats:?}"
    );

    gfx_text(&gpu, 4);
    let text = gpu.borrow().surfaces.surface_version(&t).unwrap();
    let block = text
        .content
        .read_pixel(6, 6)
        .expect("a text prefix reads blocks too")
        .unwrap();
    assert_eq!(
        Some(block),
        text.read_pixels(yu_gfx::HoldKind::Readback).unwrap().get().pixel(6, 6),
        "the block matches the full read"
    );
}

#[test]
fn cginfo_over_a_released_sink_answers_minus_one_with_a_diag() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let (gpu, _, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
    scale(&gpu, "SIZE", 128, 128, None);
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 1 });
    gpu.borrow_mut().surfaces.set_surface_sink(Box::new(NoSink));
    drop(renderer);
    let args = vec![
        arg("CGINFO", "ID", Value::Str(b"T".to_vec())),
        arg("CGINFO", "ONMOUSE", Value::Int(1)),
    ];
    let mut sampler = VersionSampler;
    let diag = gpu
        .borrow_mut()
        .query_info_with("CGINFO", &args, Some(&mut sampler))
        .expect_err("a failed block read answers the diag");
    assert_eq!(diag.code, "gpu.surface_sink.released");
}

struct NoSink;

impl yu_gfx::SurfaceSink for NoSink {
    fn execute(
        &mut self,
        _: &yu_gfx::SurfaceCommand,
        _: &[yu_gfx::surface::session::SurfaceInput],
    ) -> yu_gfx::surface::session::SurfaceOutcome {
        yu_gfx::surface::session::SurfaceOutcome::Cpu
    }

    fn published(&mut self, _: &yu_gfx::SurfaceCommand) {}

    fn flush(&mut self) -> bool {
        false
    }
}

struct VersionSampler;

impl yu_gfx::TextureSampler for VersionSampler {
    fn size(&mut self, _: &yu_gfx::TextureRef) -> Option<yu_gfx::SizeU32> {
        None
    }

    fn sample(&mut self, _: &yu_gfx::TextureRef, _: i64, _: i64) -> Option<[u8; 4]> {
        None
    }
}
