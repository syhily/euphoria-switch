use std::rc::Rc;

use yu_gfx::BlendMode;
use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::MaskTransform;
use yu_gfx::Op;
use yu_gfx::Pass;
use yu_gfx::PassTarget;
use yu_gfx::TextureRef;
use yu_gfx::TransitionDraw;
use yu_gfx::Viewport;
use yu_render::core::RenderTuning;
use yu_render::core::TextureStore;
use yu_render::wgpu::GpuContext;
use yu_render::wgpu::WgpuRenderer;
use yu_vfs::MemSource;

use crate::dk_present::vectors;
use crate::dk_present::vectors::HEIGHT;
use crate::dk_present::vectors::ProbeVector;
use crate::dk_present::vectors::WIDTH;

fn frame(vector: &ProbeVector, id: u64) -> CompositorFrame {
    let p = vector.params;
    let mut frame = CompositorFrame::new(id, Viewport::new(WIDTH, HEIGHT));
    let bg = Rc::new(Layer {
        id: LayerId::new("probe-bg"),
        texture: TextureRef::Asset(b"bg".to_vec().into()),
        ..Layer::default()
    });
    let fg = Rc::new(Layer {
        id: LayerId::new("probe-fg"),
        texture: TextureRef::Asset(b"fg".to_vec().into()),
        blend: BlendMode::from_code(i64::from(p.mode_code)).expect("built-in probe blend mode"),
        alpha: p.layer_a as i16,
        alpha_aware: p.flags & 1 != 0,
        ..Layer::default()
    });
    let draw = if p.flags & 2 != 0 {
        Op::Transition(TransitionDraw {
            layer: fg.clone(),
            from: fg.texture.clone(),
            to: Some(TextureRef::Asset(b"mask".to_vec().into())),
            to_base: None,
            fade: 0.0,
            t: p.t as i16,
            ta: p.ta as i16,
            tid: None,
            from_layer: None,
            to_layer: None,
            mask_transform: MaskTransform {
                reverse: false,
                flip_h: false,
                flip_v: false,
            },
        })
    } else {
        Op::Layer(fg.clone())
    };
    frame.passes.push(Pass {
        target: PassTarget::Screen,
        clear: Some(Clear::default_black()),
        ops: vec![Op::Layer(bg.clone()), draw],
    });
    frame.layers = vec![bg, fg];
    frame
}

pub fn verify_compositor(ctx: &GpuContext, mut checkpoint: impl FnMut(&str)) -> Result<(), String> {
    let mut textures = TextureStore::new(Box::new(MemSource::new()), vec![]);
    let input = vectors::vectors().next().expect("built-in copy vector");
    textures.insert_rgba(b"bg", WIDTH, HEIGHT, input.dst);
    textures.insert_rgba(b"fg", WIDTH, HEIGHT, input.src);
    textures.insert_rgba(b"mask", WIDTH, HEIGHT, input.mask);
    let tuning = RenderTuning {
        text_gpu: false,
        exact_compute: true,
        exact_carry_relaxed: true,
        raster_simple_layers: true,
        pipeline_prewarm: false,
        ..Default::default()
    };
    let mut renderer =
        WgpuRenderer::new_with_context_and_tuning(textures, ctx.clone(), tuning).map_err(|e| e.to_string())?;
    for (i, vector) in vectors::vectors().enumerate() {
        checkpoint(vector.name);
        let out = renderer
            .render_frame_streaming(&frame(&vector, i as u64 + 1))
            .map_err(|e| e.to_string())?;
        if out.report.skipped_ops_total != 0 || out.stats.readback_bytes != 0 {
            return Err(format!(
                "{}: unexpected skipped operation or streaming readback",
                vector.name
            ));
        }
        let (_, w, h, texture) = renderer.screen_target().ok_or("missing verification target")?;
        let pixels = yu_render::wgpu::readback::dump_texture(ctx, texture, w, h).map_err(|e| e.to_string())?;
        if pixels.len() != vector.expected.len() {
            return Err(format!("{}: size mismatch", vector.name));
        }
        let masked = vector.params.flags & 2 != 0;
        let pixel_alpha = vector.params.flags & 1 != 0;
        let tolerance = if masked { 1 } else { 2 };
        let mut worst = 0u8;
        for (index, (actual, expected)) in pixels.iter().zip(&vector.expected).enumerate() {
            let channel = (index % 4) as u8;
            if channel == 3 && pixel_alpha && !masked {
                continue;
            }
            let delta = actual.abs_diff(*expected);
            if delta > tolerance {
                return Err(format!(
                    "{}: pixel {} channel {} CPU={} GPU={} exceeds the {tolerance} rounding tolerance",
                    vector.name,
                    index / 4,
                    index % 4,
                    vector.expected[index],
                    pixels[index]
                ));
            }
            worst = worst.max(delta);
        }
        checkpoint(&format!("{}: max channel delta {worst}", vector.name));
    }
    checkpoint("PASS wgpu scene vectors");
    Ok(())
}
