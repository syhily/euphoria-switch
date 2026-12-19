use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;

use crate::arg;
use crate::call;
use crate::matrix::Change::Paint;
use crate::matrix::SIZES;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::Copy;
use crate::matrix::Step::Create;
use crate::matrix::Step::Modify;
use crate::matrix::Step::Render;
use crate::matrix::blend;
use crate::matrix::exhaustive::SIZE;
use crate::matrix::exhaustive::exhaust;
use crate::matrix::runner::Runner;
use crate::matrix::step::check_report;
use crate::matrix::step::check_state;
use crate::matrix::step_event::event;
use crate::screen_copy_table;

#[test]
fn all_ordered_pairs_and_triples() {
    exhaust(false);
}

#[test]
fn gpu_ordered_pairs_and_triples() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    exhaust(true);
}

const ALPHAS: [i64; 11] = [0, 1, 2, 63, 64, 127, 128, 129, 254, 255, 256];

fn alpha_boundaries(gpu: bool) {
    let table = screen_copy_table();
    let mut config = GfxConfig::new(Viewport::new(1, 1));
    config.clear = yu_gfx::Clear::explicit([0, 0, 0, 255]);
    let mut gfx = GfxState::new(table.clone(), config);
    let mut runner = Runner::new(gpu);
    let cg = |key, value| arg(&table, "CG", key, value);
    for (index, alpha) in ALPHAS.into_iter().enumerate() {
        let frame = index as u64 + 1;
        for ev in [
            VmEvent::FrameStart { frame },
            event(&table, frame, Canvas(0, (1, 1))),
            event(&table, frame, Modify(0, Paint(1, 0xffffff, None))),
            call(
                frame,
                "CG",
                vec![cg("ID", Value::Str(b"A".to_vec())), cg("A", Value::Int(alpha))],
            ),
            VmEvent::FrameEnd { frame },
        ] {
            gfx.on_event(&ev);
        }
        check_state(&gfx).unwrap();
        let id = yu_gfx::path::normalize(b"A", None, false).path;
        assert_eq!(i64::from(gfx.layer(&id).unwrap().alpha), alpha);
        let expected_soft =
            yu_gfx::surface::kernels::RowKernel::new(yu_gfx::BlendMode::Normal, alpha as i16, true, 0, 1)
                .blend([0, 0, 0, 255], [255, 255, 255, 255]);
        let expected_model = blend::Job::new(0, alpha, true, 0, 1).blend([0, 0, 0, 255], [255, 255, 255, 255]);
        assert_eq!(expected_model, expected_soft, "model A={alpha}");
        let snapshot = gfx.frame();
        let out = runner.soft.render_frame(&snapshot);
        check_report(&out.report).unwrap();
        assert_eq!(out.surface.rgba, expected_soft, "software A={alpha}");
        if let Some(gpu) = &mut runner.gpu {
            let out = gpu.render_frame(&snapshot).unwrap();
            check_report(&out.report).unwrap();
            let a = (alpha.clamp(0, 255) as f64) / 255.0;
            let expected_rgb = (a * 255.0).round() as u8;
            let expected_alpha = (255.0 * (1.0 - a + a * a)).round() as u8;
            for c in 0..3 {
                assert_eq!(
                    out.surface.rgba[c], expected_rgb,
                    "GPU A={alpha} color: {:?}",
                    out.surface.rgba
                );
            }
            assert!(
                out.surface.rgba[3].abs_diff(expected_alpha) <= 1,
                "GPU A={alpha} alpha: {:?} vs {expected_alpha}",
                out.surface.rgba
            );
        }
    }
}

#[test]
fn layer_alpha_boundaries() {
    alpha_boundaries(false);
}

#[test]
fn gpu_layer_alpha_boundaries() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    alpha_boundaries(true);
}

fn intervals(n: usize) -> Vec<(i64, i64)> {
    let n = n as i64;
    let edges = [-1, 0, 1, n - 1, n, n + 1];
    let mut spans = Vec::new();
    for (i, &lo) in edges.iter().enumerate() {
        for &hi in &edges[i..] {
            spans.push((lo, hi));
        }
    }
    spans
}

fn pixel_boundaries(gpu: bool) {
    let mut runner = Runner::new(gpu);
    let mut rectangles = 0;
    for size in SIZES {
        for (x, x2) in intervals(size.0) {
            for (y, y2) in intervals(size.1) {
                let rect = Some([x, y, x2, y2]);
                let steps = [
                    Create(0),
                    Copy(0, 1, true, rect),
                    Copy(0, 2, false, rect),
                    Modify(0, Paint(1, 0xff00ff, rect)),
                    Modify(0, Paint(2, 1, rect)),
                    Modify(0, Paint(3, 0x0017ac42, rect)),
                    Render,
                ];
                if let Err((index, err)) = runner.run(size, 42, &steps) {
                    panic!("size={size:?} rect={rect:?} step={index} {err:?}");
                }
                rectangles += 1;
            }
        }
    }
    assert_eq!(rectangles, 21 * 21 * SIZES.len());
    let mut colors = 0;
    for rgb in [0, 0xffffff, 0xff0000, 0x00ff00, 0x0000ff, 0x17ac42] {
        for alpha in ALPHAS {
            let steps = [
                Create(0),
                Modify(0, Paint(3, ((alpha.min(255) as u32) << 24) | rgb, None)),
                Copy(0, 1, false, None),
                Modify(0, Paint(2, (alpha as u32 + 127) & 255, None)),
                Modify(0, Paint(2, alpha as u32, None)),
                Render,
            ];
            if let Err((index, err)) = runner.run(SIZE, 42, &steps) {
                panic!("rgb={rgb:#08x} alpha={alpha} step={index} {err:?}");
            }
            colors += 1;
        }
    }
    eprintln!("matrix: rectangles={rectangles} colors={colors}");
}

#[test]
fn clipped_rectangles_and_channel_extremes() {
    pixel_boundaries(false);
}

#[test]
fn gpu_clipped_rectangles_and_channel_extremes() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    pixel_boundaries(true);
}
