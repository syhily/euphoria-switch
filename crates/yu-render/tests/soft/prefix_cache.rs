use std::rc::Rc;

use yu_gfx::BlendMode;
use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::LayerKind;
use yu_gfx::Op;
use yu_gfx::Pass;
use yu_gfx::PassTarget;
use yu_gfx::SizeU32;
use yu_gfx::TextureRef;
use yu_gfx::Viewport;
use yu_render::core::RenderTuning;
use yu_render::core::TextureStore;
use yu_render::soft::SoftRenderer;
use yu_vfs::MemSource;

fn make_renderer() -> SoftRenderer {
    let store = TextureStore::new_with_tuning(Box::new(MemSource::new()), Vec::new(), RenderTuning::default());
    SoftRenderer::new_with_tuning(store, RenderTuning::default())
}

#[allow(clippy::too_many_arguments)]
fn block(id: &[u8], x: f64, y: f64, w: u32, h: u32, rgba: [u8; 4], alpha: i16, blend: BlendMode) -> Op {
    Op::Layer(Rc::new(Layer {
        id: LayerId::new(id),
        kind: LayerKind::Image {
            size: Some(SizeU32 { width: w, height: h }),
        },
        texture: TextureRef::SolidBlack1x1,
        fill: Some(rgba),
        alpha,
        blend,
        transform: yu_gfx::Transform {
            x,
            y,
            affine: Default::default(),
        },
        ..Default::default()
    }))
}

fn make_frame(seq: u64, ops: Vec<Op>) -> CompositorFrame {
    let mut frame = CompositorFrame::new(seq, Viewport::new(64, 48));
    frame.clear = Clear::explicit([5, 10, 20, 255]);
    frame.passes.push(Pass {
        target: PassTarget::Screen,
        clear: None,
        ops,
    });
    frame
}

#[test]
fn prefix_cache_matches_full_repaint_byte_for_byte_across_dynamic_sequences() {
    let mut cached = make_renderer();
    let mut full = make_renderer();
    full.set_prefix_cache_enabled(false);

    let bg_a = block(b"bg", 0.0, 0.0, 64, 48, [120, 130, 140, 255], 256, BlendMode::Normal);
    let bg_b = block(b"bg", 0.0, 0.0, 64, 48, [200, 100, 50, 255], 256, BlendMode::Normal);
    let mid = block(b"mid", 4.0, 4.0, 30, 20, [50, 80, 200, 255], 180, BlendMode::Normal);

    for step in 0..80u64 {
        let tail_alpha = 40 + ((step * 7) % 210) as i16;
        let tail = block(
            b"text",
            8.0,
            12.0,
            24,
            10,
            [250, 240, 230, 255],
            tail_alpha,
            BlendMode::Normal,
        );
        let footer = block(
            b"footer",
            0.0,
            36.0,
            64,
            12,
            [30, 40, 60, 255],
            (120 + (step % 130)) as i16,
            BlendMode::Normal,
        );
        let mut ops = vec![bg_a.clone(), mid.clone(), tail, footer];
        if step % 7 == 3 {
            ops[0] = bg_b.clone();
        }
        if step % 11 == 5 {
            ops.insert(
                1,
                block(b"mid2", 20.0, 8.0, 18, 18, [255, 0, 80, 255], 128, BlendMode::Normal),
            );
        }
        if step % 13 == 0 {
            ops.truncate(2);
        }
        let mut frame = make_frame(step, ops);
        frame.frame = step + 1000;

        let out_cached = cached.render_frame(&frame);
        let out_full = full.render_frame(&frame);
        if out_cached.surface.rgba != out_full.surface.rgba {
            let first = out_cached
                .surface
                .rgba
                .iter()
                .zip(&out_full.surface.rgba)
                .position(|(a, b)| a != b)
                .unwrap_or(0);
            let px = first / 4;
            panic!(
                "frame {step} pixel mismatch at ({},{}) cached={:?} full={:?} ops={} first_op_bg={}",
                px % 64,
                px / 64,
                &out_cached.surface.rgba[first..first + 4],
                &out_full.surface.rgba[first..first + 4],
                frame.passes[0].ops.len(),
                step % 7 == 3
            );
        }
        assert_eq!(
            out_cached.report.ops_drawn, out_full.report.ops_drawn,
            "frame {step} ops_drawn mismatch"
        );
        assert_eq!(
            out_cached.report.ops_total, out_full.report.ops_total,
            "frame {step} ops_total mismatch"
        );
        assert_eq!(
            out_cached.report.skipped_ops_total, out_full.report.skipped_ops_total,
            "frame {step} skipped_ops mismatch"
        );
    }
}

#[test]
fn prefix_cache_handles_offscreen_pass_change_and_reset() {
    let mut cached = make_renderer();
    let mut full = make_renderer();
    full.set_prefix_cache_enabled(false);

    for step in 0..10u64 {
        let mut frame = make_frame(
            step,
            vec![
                block(b"bg", 0.0, 0.0, 64, 48, [10, 20, 30, 255], 256, BlendMode::Normal),
                block(
                    b"fg",
                    5.0,
                    5.0,
                    10,
                    10,
                    [255, 200, 0, 255],
                    (50 + step * 20) as i16,
                    BlendMode::Normal,
                ),
            ],
        );
        frame.passes.insert(
            0,
            Pass {
                target: PassTarget::Offscreen(LayerId::new(b":/W1/G")),
                clear: None,
                ops: vec![block(
                    b"off",
                    0.0,
                    0.0,
                    8,
                    8,
                    [step as u8, 0, 0, 255],
                    256,
                    BlendMode::Normal,
                )],
            },
        );
        let a = cached.render_frame(&frame);
        let b = full.render_frame(&frame);
        assert_eq!(a.surface.rgba, b.surface.rgba);
    }

    cached.reset();
    let frame = make_frame(
        99,
        vec![block(
            b"bg",
            0.0,
            0.0,
            64,
            48,
            [200, 10, 10, 255],
            256,
            BlendMode::Normal,
        )],
    );
    let after_reset = cached.render_frame(&frame);
    full.reset();
    let full_after_reset = full.render_frame(&frame);
    assert_eq!(after_reset.surface.rgba, full_after_reset.surface.rgba);
}
