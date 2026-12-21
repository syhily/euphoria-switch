use std::cell::RefCell;
use std::rc::Rc;

use yu_engine::capture::GfxCapture;
use yu_format::Codec;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::Viewport;
use yu_model::event::CapturedImage;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::soft::SoftRenderer;
use yu_render::soft::Surface;
use yu_render::soft::Texture;
use yu_test_support::repo_bytes;
use yu_vfs::SharedMem;

use crate::arg;
use crate::call;
use crate::glyph_helpers::PAPER;
use crate::glyph_helpers::check_glyph_copy;
use crate::glyph_helpers::glyph_store;
use crate::image_glyph_freeze::frozen_image_glyph;
use crate::plain_text_freeze::frozen_plain_text;
use crate::screen_copy_table;
use crate::screen_crop::patch_store;

#[test]
pub(super) fn plain_text_embedded_font_freezes_clamped_pixels_before_render() {
    let font = yu_font::FontSource::from_bytes(
        repo_bytes!("/localization/fonts/MiSans.ttf").to_vec(),
        yu_font::FaceOrigin::Embedded,
    )
    .unwrap();
    let family = font.catalog()[0].name.clone();
    let mut composer = yu_render::core::TextComposer::with_source(font);
    composer.set_default_font(Some(family));
    let composer = Rc::new(RefCell::new(composer));
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(24, 24)));
    yu_engine::engine::connect_command_text(&mut gfx, composer.clone());
    let cg = |key, value| arg(&table, "CG", key, value);
    let act = |key, value| arg(&table, "CGACT", key, value);
    let src = || act("ID", Value::Str(b"src".to_vec()));
    let fill = || {
        call(
            1,
            "CGACT",
            vec![
                src(),
                act("RECTPAINT3", Value::Int(1)),
                act("SET", Value::Int(0xff0c2436)),
            ],
        )
    };
    let text = |frame| {
        call(
            frame,
            "CGACT",
            vec![
                src(),
                act("TEXT", Value::Int(1)),
                act("SETSTR", Value::Str(b"AB".to_vec())),
                act("X", Value::Int(-3)),
            ],
        )
    };
    for ev in [
        VmEvent::FrameStart { frame: 1 },
        call(
            1,
            "CG",
            vec![
                cg("ID", Value::Str(b"src".to_vec())),
                cg("Z", Value::Int(0)),
                cg("FILE", Value::Str(Vec::new())),
                cg("SX", Value::Int(24)),
                cg("SY", Value::Int(24)),
            ],
        ),
        fill(),
        text(1),
        call(
            1,
            "CGACT",
            vec![
                src(),
                act("ID2", Value::Str(b"saved".to_vec())),
                act("COPY2", Value::Int(1)),
            ],
        ),
    ] {
        gfx.on_event(&ev);
    }
    let draw = yu_gfx::TextDraw {
        target: yu_gfx::path::normalize(b"src", None, false).path,
        bytes: b"AB".to_vec(),
        codec: yu_format::Codec::Cp932,
        x: 0,
        y: 0,
        set: 0,
        bno: None,
        style: Default::default(),
        image: None,
    };
    let base = Texture {
        width: 24,
        height: 24,
        rgba: PAPER.repeat(24 * 24),
    };
    let (expected, stats) = composer.borrow_mut().compose_layer(&base, &[draw], None);
    assert_eq!((stats.glyphs, stats.missing), (2, 0));
    let expected = expected.unwrap().rgba;
    assert_ne!(expected, base.rgba);
    let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
    assert!(gfx.copies().is_empty() && gfx.frame().text_draws.is_empty());
    assert_eq!(capture.capture(&gfx, b"saved").unwrap().unwrap().rgba, expected);
    for ev in [fill(), VmEvent::FrameEnd { frame: 1 }, VmEvent::FrameStart { frame: 2 }] {
        gfx.on_event(&ev);
    }
    assert_eq!(capture.capture(&gfx, b"src").unwrap().unwrap().rgba, base.rgba);
    gfx.on_event(&(text(2)));
    assert_eq!(capture.capture(&gfx, b"src").unwrap().unwrap().rgba, expected);
    let replacement = CapturedImage {
        width: 24,
        height: 24,
        rgba: base.rgba,
    };
    assert!(capture.restore(&mut gfx, b"src", &replacement).unwrap());
    gfx.on_event(&(text(2)));
    let frame = gfx.frame();
    assert_eq!(frame.text_draws.len(), 1, "restored asset needs a fresh text draw");
    assert_eq!(capture.capture(&gfx, b"saved").unwrap().unwrap().rgba, expected);
}

#[test]
pub(super) fn plain_text_copy_soft_and_save() {
    for copy in ["COPY", "COPY2"] {
        let (frame, id, expected) = frozen_plain_text(copy);
        let mut renderer = SoftRenderer::new(glyph_store());
        renderer.render_frame(&frame);
        assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
    }
}

#[test]
pub(super) fn plain_text_copy_gpu() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    for copy in ["COPY", "COPY2"] {
        let (frame, id, expected) = frozen_plain_text(copy);
        let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
            glyph_store(),
            yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
        )
        .unwrap();
        renderer.set_defer_snapshots(false);
        renderer.render_frame_streaming(&frame).unwrap();
        assert_eq!(renderer.read_snapshot(id).unwrap().rgba, expected);
    }
}

#[test]
pub(super) fn cold_glyph_copy_soft_and_save() {
    for base in ["asset", "fill", "snapshot"] {
        for copy in ["COPY", "COPY2"] {
            let mut renderer = SoftRenderer::new(patch_store(&Surface::new(3, 2, PAPER)));
            let (frame, id, expected) = frozen_image_glyph(renderer.textures_mut(), base, copy);
            renderer.render_frame(&frame);
            assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
        }
    }
}

#[test]
pub(super) fn cold_glyph_copy_gpu() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    for base in ["asset", "fill", "snapshot"] {
        for copy in ["COPY", "COPY2"] {
            let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
                patch_store(&Surface::new(3, 2, PAPER)),
                yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
            )
            .unwrap();
            renderer.set_defer_snapshots(false);
            let (frame, id, expected) = frozen_image_glyph(renderer.textures_mut(), base, copy);
            renderer.render_frame_streaming(&frame).unwrap();
            assert_eq!(renderer.read_snapshot(id).unwrap().rgba, expected);
        }
    }
}

#[test]
pub(super) fn resident_glyph_copy_soft_and_save() {
    for base in ["asset", "fill", "snapshot"] {
        for copy in ["COPY", "COPY2"] {
            let mut renderer = SoftRenderer::new(glyph_store());
            let (frame, id, expected) = frozen_image_glyph(renderer.textures_mut(), base, copy);
            renderer.render_frame(&frame);
            assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
        }
    }
}

#[test]
pub(super) fn resident_glyph_copy_gpu() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    for base in ["asset", "fill", "snapshot"] {
        for copy in ["COPY", "COPY2"] {
            let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
                glyph_store(),
                yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
            )
            .unwrap();
            renderer.set_defer_snapshots(false);
            let (frame, id, expected) = frozen_image_glyph(renderer.textures_mut(), base, copy);
            renderer.render_frame_streaming(&frame).unwrap();
            assert_eq!(renderer.read_snapshot(id).unwrap().rgba, expected);
        }
    }
}

#[test]
pub(super) fn soft_glyph_copy_pixels() {
    for base in ["asset", "fill", "snapshot"] {
        let mut renderer = SoftRenderer::new(glyph_store());
        check_glyph_copy(base, |frame, id| {
            (
                renderer.render_frame(frame).surface,
                renderer.snapshot_surface(id).unwrap().clone(),
            )
        });
    }
}

#[test]
pub(super) fn gpu_glyph_copy_pixels() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    for base in ["asset", "fill", "snapshot"] {
        let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
            glyph_store(),
            yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
        )
        .unwrap();
        check_glyph_copy(base, |frame, id| {
            (
                renderer.render_frame(frame).unwrap().surface,
                renderer.read_snapshot(id).unwrap(),
            )
        });
    }
}
