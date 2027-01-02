use std::rc::Rc;
use std::sync::Arc;

use yu_engine::capture::GfxCapture;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::SizeU32;
use yu_gfx::TextureRef;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_test_support::soft::SoftRenderer;
use yu_test_support::soft::Surface;
use yu_test_support::soft::TextureStore;
use yu_vfs::MemSource;

use crate::arg;
use crate::call;
use crate::screen_copy_table;

pub(super) fn cropped_copy(rect: [i64; 4], source: &[u8], pixels: &Surface) -> (GfxState, CopyId) {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
    crate::attach_store(&mut gfx, patch_store(pixels));
    {
        gfx.set_asset_size(b"patch", SizeU32 { width: 3, height: 2 });
        gfx.on_event(
            &(call(
                0,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"src".to_vec())),
                    arg(&table, "CG", "Z", Value::Int(0)),
                    arg(&table, "CG", "FILE", Value::Str(b"patch".to_vec())),
                ],
            )),
        );
    }
    let mut args = vec![
        arg(&table, "CGACT", "ID", Value::Str(source.to_vec())),
        arg(&table, "CGACT", "ID2", Value::Str(b"THUMB".to_vec())),
        arg(&table, "CGACT", "COPY2", Value::Int(1)),
    ];
    for (field, value) in ["X", "Y", "X2", "Y2"].into_iter().zip(rect) {
        args.push(arg(&table, "CGACT", field, Value::Int(value)));
    }
    for ev in [
        VmEvent::FrameStart { frame: 1 },
        call(1, "CGACT", args),
        VmEvent::FrameEnd { frame: 1 },
    ] {
        gfx.on_event(&ev);
    }
    let TextureRef::Snapshot(id) = gfx
        .tree
        .layer(&yu_gfx::path::normalize(b"THUMB", None, false).path)
        .unwrap()
        .texture
    else {
        panic!("expected the frozen thumbnail")
    };
    (gfx, id)
}

fn screen_pixels() -> Surface {
    let mut screen = Surface::new(3, 2, [42, 42, 42, 255]);
    screen.set_pixel(2, 0, [255, 0, 0, 128]);
    screen.set_pixel(2, 1, [0, 0, 255, 255]);
    screen
}

pub(super) fn cropped_screen(rect: [i64; 4]) -> (GfxState, CopyId) {
    cropped_copy(rect, b":/W0/", &screen_pixels())
}

pub(super) fn check_crops(mut check: impl FnMut([i64; 4], &Surface, &[u8])) {
    let a = [9, 10, 11, 0];
    let b = [12, 13, 14, 128];
    let c = [15, 16, 17, 255];
    let d = [18, 19, 20, 255];
    let e = [21, 22, 23, 128];
    let f = [24, 25, 26, 0];
    let screen = Arc::new(Surface {
        width: 3,
        height: 2,
        rgba: [a, b, c, d, e, f].concat(),
    });
    for (rect, expected) in [
        ([1, 0, 3, 1], vec![b, c, e, f]),
        ([-1, -1, 1, 0], vec![a, b]),
        ([1, 1, 3, 2], vec![e, f]),
        ([3, 2, 5, 3], vec![f]),
    ] {
        check(rect, &screen, &expected.concat());
    }
}

fn rgb_of(rgba: &[u8]) -> Vec<u8> {
    rgba.chunks_exact(4).flat_map(|px| px[..3].iter().copied()).collect()
}

fn crop_surface(surface: &Surface, [x, y, x2, y2]: [i64; 4]) -> Vec<u8> {
    let (w, h) = (i64::from(surface.width) - 1, i64::from(surface.height) - 1);
    let (x0, y0, x1, y1) = (
        x.clamp(0, w) as u32,
        y.clamp(0, h) as u32,
        x2.clamp(0, w) as u32,
        y2.clamp(0, h) as u32,
    );
    let mut out = Vec::new();
    for row in y0..=y1 {
        let start = ((row * surface.width + x0) * 4) as usize;
        out.extend_from_slice(&surface.rgba[start..start + ((x1 - x0 + 1) * 4) as usize]);
    }
    out
}

pub(super) fn clamped_copy_dimensions([x, y, x2, y2]: [i64; 4]) -> (u32, u32) {
    let x = x.clamp(0, 2);
    let y = y.clamp(0, 1);
    let x2 = x2.clamp(0, 2);
    let y2 = y2.clamp(0, 1);
    ((x2 - x + 1).max(0) as u32, (y2 - y + 1).max(0) as u32)
}

pub(super) fn patch_store(pixels: &Surface) -> TextureStore {
    let mut store = TextureStore::new(Box::new(MemSource::new()), Vec::new());
    store.insert_rgba(b"patch", pixels.width, pixels.height, pixels.rgba.clone());
    store
}

pub(super) fn patch_frame(
    width: u32,
    height: u32,
    file: &[u8],
    mode: i64,
    alpha: i64,
    filter: yu_gfx::FilterMode,
) -> CompositorFrame {
    let table = screen_copy_table();
    let mut config = GfxConfig::new(Viewport::new(width, height));
    config.clear = yu_gfx::Clear::explicit([60, 120, 180, 255]);
    config.filter = yu_gfx::TextureFilter::engine_settings(filter, filter, yu_gfx::MipFilter::None);
    let mut gfx = GfxState::new(table.clone(), config);
    for ev in [
        VmEvent::FrameStart { frame: 1 },
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"src".to_vec())),
                arg(&table, "CG", "Z", Value::Int(0)),
                arg(&table, "CG", "FILE", Value::Str(file.to_vec())),
                arg(&table, "CG", "MODE", Value::Int(mode)),
                arg(&table, "CG", "A", Value::Int(alpha)),
                arg(&table, "CG", "SX", Value::Int(width.into())),
                arg(&table, "CG", "SY", Value::Int(height.into())),
            ],
        ),
        VmEvent::FrameEnd { frame: 1 },
    ] {
        gfx.on_event(&ev);
    }
    gfx.frame()
}

#[test]
pub(super) fn save_screen_copy_clamps_and_copies_compact_regions() {
    check_crops(|rect, screen, expected| {
        for source in [b":/W0/".as_slice(), b"src"] {
            let (mut gfx, _) = cropped_copy(rect, source, screen);
            let mut capture = GfxCapture::new(patch_store(screen));
            let frozen_size = gfx
                .layer_surface(&yu_gfx::path::normalize(b"THUMB", None, false).path)
                .map(|surface| surface.size());
            let image = capture.capture(&mut gfx, b"THUMB").unwrap().unwrap();
            assert_eq!(
                (image.width, image.height),
                clamped_copy_dimensions(rect),
                "rect={rect:?}, source={source:?}, frozen={frozen_size:?}"
            );
            let want = if source == b"src" {
                expected.to_vec()
            } else {
                let thumb = yu_gfx::path::normalize(b"THUMB", None, false).path;
                Rc::make_mut(&mut gfx.tree.nodes.get_mut(&thumb).unwrap().layer).visible = false;
                let rendered = SoftRenderer::new(patch_store(screen))
                    .render_frame(&gfx.frame())
                    .surface;
                crop_surface(&rendered, rect)
            };
            assert_eq!(rgb_of(&image.rgba), rgb_of(&want), "rect={rect:?}, source={source:?}");
        }
    });
}

#[test]
pub(super) fn save_applies_screen_and_layer_crops_in_command_order() {
    let (mut gfx, _) = cropped_screen([1, 0, 2, 1]);
    let table = screen_copy_table();
    for ev in [
        VmEvent::FrameStart { frame: 2 },
        call(
            2,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", Value::Str(b"THUMB".to_vec())),
                arg(&table, "CGACT", "ID2", Value::Str(b"SECOND".to_vec())),
                arg(&table, "CGACT", "COPY", Value::Int(1)),
                arg(&table, "CGACT", "X", Value::Int(1)),
                arg(&table, "CGACT", "Y", Value::Int(0)),
                arg(&table, "CGACT", "X2", Value::Int(1)),
                arg(&table, "CGACT", "Y2", Value::Int(1)),
            ],
        ),
        VmEvent::FrameEnd { frame: 2 },
    ] {
        gfx.on_event(&ev);
    }
    let screen = screen_pixels();
    let mut capture = GfxCapture::new(patch_store(&screen));
    let image = capture.capture(&mut gfx, b"SECOND").unwrap().unwrap();
    assert_eq!((image.width, image.height), (1, 2));
    assert_eq!(image.rgba, [[255, 0, 0, 128], [0, 0, 255, 255]].concat());
}

#[test]
pub(super) fn soft_copy_clips_and_preserves_alpha() {
    check_crops(|rect, pixels, expected| {
        let (gfx, id) = cropped_copy(rect, b"src", pixels);
        let mut renderer = SoftRenderer::new(patch_store(pixels));
        renderer.render_frame(&gfx.frame());
        assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected, "rect={rect:?}");
    });
}

#[test]
pub(super) fn gpu_copy_clips_and_preserves_alpha() {
    if !crate::gpu_adapter_available() {
        return;
    }
    check_crops(|rect, pixels, expected| {
        let (gfx, id) = cropped_copy(rect, b"src", pixels);
        let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
            patch_store(pixels),
            crate::test_gpu_context().expect("gpu adapter available"),
        )
        .unwrap();
        renderer.render_frame_streaming(&gfx.frame()).unwrap();
        assert_eq!(renderer.read_snapshot(id).unwrap().rgba, expected, "rect={rect:?}");
    });
}
