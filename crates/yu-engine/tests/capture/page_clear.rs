use yu_engine::capture::GfxCapture;
use yu_format::Codec;
use yu_gfx::CopyId;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::TextureRef;
use yu_gfx::Viewport;
use yu_model::value::Value;
use yu_render::soft::SoftRenderer;
use yu_render::soft::Surface;
use yu_vfs::SharedMem;

use crate::arg;
use crate::call;
use crate::glyph_helpers::PAPER;
use crate::glyph_helpers::glyph_store;
use crate::resident_copy::NoLookup;
use crate::screen_copy_table;
use crate::screen_crop::patch_store;

#[test]
pub(super) fn capture_blank_canvas_matches_transparent_origin_and_black_padding() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(7, 5)));
    let mut capture = GfxCapture::new(patch_store(&Surface::new(1, 1, [0; 4])), SharedMem::new(Codec::Cp932));
    for (w, h) in [(3, 3), (7, 5), (1, 4), (4, 1)] {
        gfx.on_event(
            &(call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"blank".to_vec())),
                    arg(&table, "CG", "FILE", Value::Str(Vec::new())),
                    arg(&table, "CG", "Z", Value::Int(1)),
                    arg(&table, "CG", "SX", Value::Int(w)),
                    arg(&table, "CG", "SY", Value::Int(h)),
                    arg(&table, "CG", "X", Value::Int(10)),
                    arg(&table, "CG", "Y", Value::Int(20)),
                ],
            )),
        );
        let blank = yu_gfx::path::normalize(b"blank", None, false).path;
        let Some(yu_gfx::FrozenSurface::Fill(fill)) = gfx.layer_surface(&blank) else {
            panic!("empty files must stay compact until an edit materializes them");
        };
        assert_eq!(
            fill.canvas,
            yu_gfx::SizeU32 {
                width: w as u32,
                height: h as u32,
            }
        );
        assert_eq!(fill.covered, yu_gfx::SizeU32 { width: 1, height: 1 });
        assert_eq!(fill.rgba, [128, 128, 128, 0]);
        assert_eq!(fill.padding, [0, 0, 0, 255]);
        let expected = |alpha: u8| {
            let mut pixels = [0, 0, 0, alpha].repeat((w * h) as usize);
            pixels[..4].copy_from_slice(&[128, 128, 128, 0]);
            pixels
        };
        let image = capture.capture(&gfx, b"blank").unwrap().unwrap();
        assert_eq!((image.width, image.height), (w as u32, h as u32));
        assert_eq!(image.rgba, expected(255));

        gfx.on_event(
            &(call(
                1,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(b"blank".to_vec())),
                    arg(&table, "CGACT", "RECTPAINT2", Value::Int(1)),
                    arg(&table, "CGACT", "SET", Value::Int(200)),
                ],
            )),
        );
        let image = capture.capture(&gfx, b"blank").unwrap().unwrap();
        let mut painted = expected(200);
        painted[3] = 200;
        assert_eq!(image.rgba, painted);
        let query = |x, y| {
            gfx.query_info_with(
                "CGINFO",
                &[
                    arg(&table, "CGINFO", "ID", Value::Str(b"blank".to_vec())),
                    arg(&table, "CGINFO", "COLOR", Value::Int(1)),
                    arg(&table, "CGINFO", "SET", Value::Int(x)),
                    arg(&table, "CGINFO", "SET2", Value::Int(y)),
                ],
                Some(&mut NoLookup),
            )
            .unwrap()
        };
        assert_eq!(query(0, 0), Value::Int(0x808080));
        assert_eq!(query(w - 1, h - 1), Value::Int(0));
        assert_eq!(query(10, 20), Value::Int(-1));
    }
}

pub(super) fn page_text_frame(page_clear_seq: u64, steps: Vec<yu_model::text::TextStep>) -> yu_model::text::TextFrame {
    yu_model::text::TextFrame {
        layer_id: b"page".to_vec(),
        output_mode: 1,
        page_clear_seq,
        cursor_x: 0,
        cursor_y: 0,
        click: false,
        bytes: Vec::new(),
        flags: Vec::new(),
        font: Default::default(),
        first_step: 0,
        total_steps: steps.len(),
        steps,
    }
}

pub(super) fn page_clear_scenario() -> (GfxState, CopyId) {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
    let cg = |key, value| arg(&table, "CG", key, value);
    let act = |key, value| arg(&table, "CGACT", key, value);
    for ev in [
        call(
            1,
            "CG",
            vec![
                cg("ID", Value::Str(b"page".to_vec())),
                cg("Z", Value::Int(0)),
                cg("FILE", Value::Str(Vec::new())),
                cg("SX", Value::Int(3)),
                cg("SY", Value::Int(2)),
            ],
        ),
        call(
            1,
            "CGACT",
            vec![
                act("ID", Value::Str(b"page".to_vec())),
                act("RECTPAINT3", Value::Int(1)),
                act("SET", Value::Int(0xff0c2436)),
            ],
        ),
    ] {
        gfx.on_event(&ev);
    }

    gfx.apply_text_frame(&page_text_frame(0, Vec::new()));
    let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
    assert_eq!(
        capture.capture(&gfx, b"page").unwrap().unwrap().rgba,
        PAPER.repeat(6),
        "selecting TEXT must not clear the existing image"
    );

    gfx.on_event(
        &(call(
            1,
            "CGACT",
            vec![
                act("ID", Value::Str(b"page".to_vec())),
                act("TEXT", Value::Int(1)),
                act("SETSTR", Value::Str(b"A".to_vec())),
            ],
        )),
    );
    let mut text = yu_model::text::TextState::default();
    text.set_window(Some((100, 100)));
    text.append_text(b"B");
    text.advance_reveal(
        0,
        yu_model::text::RevealInput {
            click: false,
            skip: false,
        },
    );
    assert!(matches!(text.steps(), [yu_model::text::TextStep::Glyph(_)]));
    gfx.apply_text_frame(&page_text_frame(0, text.steps().to_vec()));
    let before = gfx.frame();
    assert_eq!(before.text_draws.len(), 1);
    assert!(before.text_layout.is_some());

    gfx.apply_text_frame(&page_text_frame(1, vec![yu_model::text::TextStep::PageClear]));
    gfx.on_event(
        &(call(
            1,
            "CGACT",
            vec![
                act("ID", Value::Str(b"page".to_vec())),
                act("ID2", Value::Str(b"saved".to_vec())),
                act("COPY2", Value::Int(1)),
            ],
        )),
    );
    let saved = yu_gfx::path::normalize(b"saved", None, false).path;
    let TextureRef::Snapshot(id) = gfx.layer(&saved).unwrap().texture else {
        panic!("PageClear COPY2 must freeze the zero surface")
    };
    (gfx, id)
}

#[test]
pub(super) fn page_clear_zeroes_image_text_and_same_tick_save() {
    let (gfx, id) = page_clear_scenario();
    let expected = [0; 4].repeat(6);
    let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
    assert_eq!(capture.capture(&gfx, b"page").unwrap().unwrap().rgba, expected);
    assert_eq!(capture.capture(&gfx, b"saved").unwrap().unwrap().rgba, expected);
    let frame = gfx.frame();
    assert!(frame.text_draws.is_empty() && frame.text_layout.is_none());
    assert!(gfx.images().is_empty() && gfx.copies().is_empty());
    let mut renderer = SoftRenderer::new(glyph_store());
    renderer.render_frame(&frame);
    assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
}

#[test]
pub(super) fn page_clear_zeroes_image_text_and_same_tick_save_gpu() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let (gfx, id) = page_clear_scenario();
    let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
        glyph_store(),
        yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
    )
    .unwrap();
    renderer.render_frame_streaming(&gfx.frame()).unwrap();
    assert_eq!(renderer.read_snapshot(id).unwrap().rgba, [0; 4].repeat(6));
}
