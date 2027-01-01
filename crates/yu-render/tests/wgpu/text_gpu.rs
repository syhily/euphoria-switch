#![cfg(feature = "backend-wgpu")]

use std::rc::Rc;
use std::sync::Arc;

use yu_font::FontSource;
use yu_gfx::BlendMode;
use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::Pass;
use yu_gfx::PassTarget;
use yu_gfx::SizeU32;
use yu_gfx::TextDraw;
use yu_gfx::TextStyle;
use yu_gfx::TextureRef;
use yu_gfx::Viewport;
use yu_gfx::layer::LayerKind;
use yu_render::core::RenderTuning;
use yu_render::core::TextureStore;
use yu_render::wgpu::GpuContext;
use yu_render::wgpu::WgpuRenderer;
use yu_render::wgpu::readback::dump_texture;
use yu_render::wgpu::text_gpu::GlyphKeyCache;
use yu_test_support::repo_bytes;
use yu_test_support::soft::render::SoftRenderer;
use yu_vfs::MemSource;

fn glyph(rgba: [u8; 4]) -> Arc<yu_font::GlyphImage> {
    Arc::new(yu_font::GlyphImage {
        width: 1,
        height: 1,
        left: 0,
        top: 0,
        advance: 0,
        rgba: rgba.to_vec(),
    })
}

#[test]
fn glyph_key_cache_dedups_by_arc_and_keeps_pixel_identity_count() {
    let first = glyph([0x11; 4]);
    let same_pixels = glyph([0x11; 4]);
    let other = glyph([0x22; 4]);
    let mut cache = GlyphKeyCache::with_capacity(4);

    let first_key = cache.key_for(&first);

    assert_eq!(cache.key_for(&first), first_key);

    assert_eq!(cache.key_for(&same_pixels), first_key);
    let other_key = cache.key_for(&other);
    assert_ne!(first_key, other_key);
}

const WIDTH: u32 = 160;
const HEIGHT: u32 = 96;
const LAYER: &[u8] = b"window";

fn store() -> TextureStore {
    let mut store = TextureStore::new(Box::new(MemSource::new()), vec![]);
    let rgba: Vec<u8> = (0..(WIDTH * HEIGHT) as usize)
        .flat_map(|i| {
            let (x, y) = (i as u32 % WIDTH, i as u32 / WIDTH);
            if (x < 8 && y < 8) || (x >= WIDTH - 8 && y >= HEIGHT - 8) {
                [0, 0, 0, 0]
            } else if y < 40 {
                [40, 60, 90, 255]
            } else {
                [200, 190, 120, 128]
            }
        })
        .collect();
    store.insert_rgba(LAYER, WIDTH, HEIGHT, rgba);
    store
}

fn text_layer() -> Rc<Layer> {
    Rc::new(Layer {
        id: LayerId::new(LAYER),
        texture: TextureRef::Asset(LAYER.to_vec().into()),
        blend: BlendMode::Normal,
        alpha_aware: true,
        kind: LayerKind::Image {
            size: Some(SizeU32 {
                width: WIDTH,
                height: HEIGHT,
            }),
        },
        ..Layer::default()
    })
}

fn draw(text: &str, x: i64, y: i64, draw_mode: i64, color: u32) -> TextDraw {
    TextDraw {
        target: LayerId::new(LAYER),
        bytes: yu_format::codec::encode_lossy(text),
        x,
        y,
        style: TextStyle {
            color,
            size_x: 22,
            size_y: 22,
            antialias: true,
            draw_mode,
            ..TextStyle::default()
        },
        set: 0,
        bno: None,
        image: None,
    }
}

fn frame(id: u64, draws: Vec<TextDraw>) -> CompositorFrame {
    let layer = text_layer();
    let mut frame = CompositorFrame::new(id, Viewport::new(WIDTH, HEIGHT));
    frame.clear = Clear::default_black();
    frame.passes.push(Pass {
        target: PassTarget::Screen,
        clear: Some(Clear::default_black()),
        ops: vec![yu_gfx::Op::Layer(Rc::clone(&layer))],
    });
    frame.layers = vec![layer];
    frame.text_draws = draws.into();
    frame
}

fn add_misans(mut text: yu_render::driver::TextComposerRef<'_>) {
    let font = Arc::new(repo_bytes!("/localization/fonts/MiSans.ttf").to_vec());
    let source = FontSource::from_bytes((*font).clone()).unwrap();
    let family = source.catalog()[0].name.clone();
    text.add_font_bytes(&[font]);
    text.set_default_font(Some(family));
}

fn renderer(ctx: &GpuContext) -> WgpuRenderer {
    let tuning = RenderTuning {
        exact_compute: true,
        ..RenderTuning::default()
    };
    let mut renderer = WgpuRenderer::new_with_context_and_tuning(store(), ctx.clone(), tuning).unwrap();
    add_misans(renderer.text_composer());
    renderer
}

fn soft_renderer() -> SoftRenderer {
    let mut renderer = SoftRenderer::new_with_tuning(store(), RenderTuning::default());
    add_misans(yu_render::driver::TextComposerRef::Owned(renderer.text_composer()));
    renderer
}

fn screen(ctx: &GpuContext, renderer: &WgpuRenderer) -> Vec<u8> {
    let (_, w, h, texture) = renderer.screen_target().unwrap();
    dump_texture(ctx, texture, w, h).unwrap()
}

#[test]
fn gpu_glyph_atlas_matches_cpu_text_composition() {
    if !crate::support::gpu_adapter_available() {
        return;
    }
    let ctx = crate::support::test_gpu_context().unwrap();
    let mut cpu = soft_renderer();
    let mut gpu = renderer(&ctx);
    let draws = vec![
        draw("こんにちは世界", 12, 8, 1, 0x00ff_ffff),
        draw("Hello Euphoria 123", 14, 42, 0, 0x00ff_3030),
        draw("混合テキスト", 40, 62, 1, 0x0040_40ff),
    ];
    let baseline = renderer(&ctx).render_frame_streaming(&frame(0, vec![])).unwrap();
    let frame = frame(1, draws);
    let cpu_out = cpu.render_frame(&frame);
    let gpu_out = gpu.render_frame_streaming(&frame).unwrap();
    assert_eq!(
        gpu_out.stats.draw_calls,
        baseline.stats.draw_calls + 4,
        "text pass: the layer composite plus three glyph groups"
    );
    assert_eq!(gpu_out.report.text_glyphs, cpu_out.report.text_glyphs);
    assert_eq!(gpu_out.report.text_missing, 0);
    let (cpu_pixels, gpu_pixels) = (cpu_out.surface.rgba.as_slice(), screen(&ctx, &gpu));
    let mut worst = 0u8;
    for (index, (c, g)) in cpu_pixels.chunks_exact(4).zip(gpu_pixels.chunks_exact(4)).enumerate() {
        let (x, y) = (index as u32 % WIDTH, index as u32 / WIDTH);
        let translucent_base = y >= 40 && !(x >= WIDTH - 8 && y >= HEIGHT - 8);
        let rgb_limit = if translucent_base { 24 } else { 2 };
        let alpha_limit = if translucent_base { 64 } else { 2 };
        for channel in 0..3 {
            let delta = c[channel].abs_diff(g[channel]);
            assert!(
                delta <= rgb_limit,
                "RGB delta {delta} at pixel {index}: cpu={c:?} gpu={g:?}"
            );
            if !translucent_base {
                worst = worst.max(delta);
            }
        }
        let alpha_delta = c[3].abs_diff(g[3]);
        assert!(
            alpha_delta <= alpha_limit,
            "alpha delta {alpha_delta} at pixel {index}: cpu={c:?} gpu={g:?}"
        );
    }
    assert!(
        worst <= 2,
        "glyphs over opaque window pixels stay within two rounding steps: {worst}"
    );

    let again = gpu.render_frame_streaming(&frame).unwrap();
    assert_eq!(
        again.stats.draw_calls, baseline.stats.draw_calls,
        "a cached text layer emits no glyph pass"
    );
    assert_eq!(
        screen(&ctx, &gpu),
        gpu_pixels,
        "a cached text layer keeps its GPU target"
    );
}

fn plain_draw(text: &str, x: i64, y: i64, color: u32) -> TextDraw {
    let mut draw = draw(text, x, y, 1, color);
    draw.style.color2 = Some(color);
    draw
}

#[test]
fn plain_text_glyphs_land_in_a_shared_r8_mask_atlas() {
    if !crate::support::gpu_adapter_available() {
        return;
    }
    let ctx = crate::support::test_gpu_context().unwrap();
    let mut gpu = renderer(&ctx);
    assert_eq!(gpu.text_atlas_pages(), (0, 0), "nothing is uploaded before a frame");
    let mixed = frame(
        7,
        vec![
            plain_draw("影付き", 10, 10, 0x0000_0000),
            plain_draw("影付き", 11, 11, 0x00ff_ffff),
            plain_draw("Hello", 10, 60, 0x00ff_3030),
            draw("勾配", 100, 10, 1, 0x0000_0000),
        ],
    );
    gpu.render_frame_streaming(&mixed).unwrap();
    let (masks, rgba) = gpu.text_atlas_pages();
    assert_eq!(masks, 1, "black, white and red tints share one R8 coverage page");
    assert_eq!(rgba, 1, "the gradient glyph keeps a composed RGBA page");
}
