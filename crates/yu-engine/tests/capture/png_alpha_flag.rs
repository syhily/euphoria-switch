use std::rc::Rc;

use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::LayerId;
use yu_gfx::SizeU32;
use yu_gfx::Viewport;
use yu_gfx::table::ParamTable;
use yu_model::value::Value;
use yu_render::core::texture::decode_asset;
use yu_test_support::soft::SoftRenderer;
use yu_test_support::soft::TextureStore;
use yu_vfs::MemSource;

use crate::arg;
use crate::call;
use crate::screen_copy_table;

fn fixture_png(w: u32, h: u32) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            if x % 2 == 0 {
                rgba.extend_from_slice(&[128, 128, 128, 0]);
            } else {
                rgba.extend_from_slice(&[(x * 20) as u8, (y * 20) as u8, 200, 255]);
            }
        }
    }
    crate::blend_pixels::png(w, h, &rgba, true)
}

fn make_state(w: u32, h: u32, png: &[u8]) -> GfxState {
    let decoded = decode_asset(png, yu_render::core::RenderTuning::default()).unwrap();
    let key: Rc<[u8]> = Rc::from(b"stand.png".as_slice());
    let tex = yu_gfx::Pixels::new(yu_gfx::surface::Texture {
        width: decoded.width,
        height: decoded.height,
        rgba: decoded.rgba,
    });
    let mut config = GfxConfig::new(Viewport::new(w, h));
    config.clear = yu_gfx::Clear::explicit([10, 120, 40, 255]);
    config.filter = yu_gfx::TextureFilter::engine_settings(
        yu_gfx::FilterMode::Point,
        yu_gfx::FilterMode::Point,
        yu_gfx::MipFilter::Point,
    );
    let mut gfx = GfxState::new(screen_copy_table(), config);
    let assets = gfx.assets.resident_assets();
    assets.set_alpha_channel(key.clone(), true);
    assets.publish(key, &tex);
    gfx.set_asset_size(b"stand.png", SizeU32 { width: w, height: h });
    gfx
}

fn load_src(gfx: &mut GfxState) {
    let table = screen_copy_table();
    gfx.on_event(&call(
        1,
        "CG",
        vec![
            arg(&table, "CG", "ID", Value::Str(b"SRC".to_vec())),
            arg(&table, "CG", "Z", Value::Int(1)),
            arg(&table, "CG", "FILE", Value::Str(b"stand.png".to_vec())),
        ],
    ));
    let src = LayerId::new(b":/W0/SRC");
    assert!(
        !gfx.tree.layer(&src).unwrap().alpha_aware,
        "CG[FILE] keeps raw field clear until synced"
    );
}

fn render(gfx: &GfxState, store: TextureStore) -> Vec<[u8; 4]> {
    let frame = gfx.frame();
    let mut soft = SoftRenderer::new(store);
    let out = soft.render_frame(&frame);
    out.surface
        .rgba
        .chunks_exact(4)
        .map(|p| [p[0], p[1], p[2], p[3]])
        .collect()
}

fn run_with(w: u32, h: u32, act: impl FnOnce(&mut GfxState, &ParamTable)) -> Vec<[u8; 4]> {
    let png = fixture_png(w, h);
    let mut gfx = make_state(w, h, &png);
    let shared = gfx.assets.resident_assets();
    let loader_store = std::rc::Rc::new(std::cell::RefCell::new(store_for(&png)));
    let loader = std::rc::Rc::clone(&loader_store);
    gfx.assets.set_asset_loader(move |key, kind| {
        let pixels = loader.borrow_mut().load_shared(key, kind)?;
        shared.set_alpha_channel(Rc::from(key), loader.borrow().has_alpha_channel(key));
        Some(pixels)
    });
    load_src(&mut gfx);
    let table = screen_copy_table();
    act(&mut gfx, &table);
    render(&gfx, store_for(&png))
}

fn store_for(png: &[u8]) -> TextureStore {
    let mut source = MemSource::new();
    source.insert(b"stand.png", png.to_vec()).unwrap();
    TextureStore::new(Box::new(source), Vec::new())
}

#[test]
fn first_render_without_preload_uses_png_alpha_channel_immediately() {
    use std::cell::RefCell;

    let w = 4u32;
    let h = 4u32;
    let png = fixture_png(w, h);
    let mut source = MemSource::new();
    source.insert(b"stand.png", png.clone()).unwrap();
    let store = Rc::new(RefCell::new(TextureStore::new(Box::new(source), Vec::new())));

    let mut config = GfxConfig::new(Viewport::new(w, h));
    config.clear = yu_gfx::Clear::explicit([10, 120, 40, 255]);
    config.filter = yu_gfx::TextureFilter::engine_settings(
        yu_gfx::FilterMode::Point,
        yu_gfx::FilterMode::Point,
        yu_gfx::MipFilter::Point,
    );
    let mut gfx = GfxState::new(screen_copy_table(), config);
    gfx.assets.set_resident_assets(store.borrow().resident_assets());
    let loader_store = Rc::clone(&store);
    let shared = gfx.assets.resident_assets();
    gfx.assets.set_asset_loader(move |key, kind| {
        let pixels = loader_store.borrow_mut().load_shared(key, kind)?;
        shared.set_alpha_channel(Rc::from(key), loader_store.borrow().has_alpha_channel(key));
        Some(pixels)
    });
    gfx.set_asset_size(b"stand.png", SizeU32 { width: w, height: h });
    load_src(&mut gfx);

    let frame = gfx.frame();
    let mut source2 = MemSource::new();
    source2.insert(b"stand.png", png).unwrap();
    let renderer_store = TextureStore::new(Box::new(source2), Vec::new());
    assert!(!renderer_store.has_alpha_channel(b"stand.png"));
    let mut soft = SoftRenderer::new(renderer_store);
    let out = soft.render_frame(&frame);
    let px: Vec<[u8; 4]> = out
        .surface
        .rgba
        .chunks_exact(4)
        .map(|p| [p[0], p[1], p[2], p[3]])
        .collect();
    assert_eq!(
        px[0],
        [10, 120, 40, 255],
        "cold first-frame draw must already respect PNG alpha"
    );
}

#[test]
fn direct_png_composites_alpha_and_only_in_place_rectpaint_clears_it() {
    let px = run_with(4, 4, |_gfx, _t| {});
    assert_eq!(px[0], [10, 120, 40, 255], "transparent half reveals background");
    assert_ne!(px[1], [128, 128, 128, 255], "transparent grey must never land as grey");

    let cleared = run_with(4, 4, |gfx, t| {
        gfx.on_event(&call(
            2,
            "CGACT",
            vec![
                arg(t, "CGACT", "ID", Value::Str(b"SRC".to_vec())),
                arg(t, "CGACT", "RECTPAINT2", Value::Int(1)),
                arg(t, "CGACT", "SET", Value::Int(255)),
            ],
        ));
    });
    assert_eq!(
        cleared[0],
        [128, 128, 128, 255],
        "RECTPAINT2 alpha=255 clears flag7e so grey becomes opaque"
    );
}

#[test]
fn resize_crop_and_copy2_preserve_png_pixel_alpha() {
    let px = run_with(4, 4, |gfx, t| {
        gfx.on_event(&call(
            2,
            "CGACT",
            vec![
                arg(t, "CGACT", "ID", Value::Str(b"SRC".to_vec())),
                arg(t, "CGACT", "RESIZE", Value::Int(1)),
                arg(t, "CGACT", "X2", Value::Int(-2)),
            ],
        ));
    });
    assert_eq!(px[0], [10, 120, 40, 255], "RESIZE pure crop keeps source flag7e");

    let copied = run_with(4, 4, |gfx, _t| {
        gfx.cgact_copy(
            yu_gfx::op::CopyKind::Copy2,
            &LayerId::new(b":/W0/SRC"),
            &LayerId::new(b":/W0/DST"),
            yu_gfx::state::CopyOffsetPair {
                x: None,
                y: None,
                x2: None,
                y2: None,
            },
        );
        gfx.on_event(&yu_model::event::VmEvent::FrameEnd { frame: 2 });
    });
    assert_eq!(copied[0], [10, 120, 40, 255], "COPY2 snapshot keeps pixel alpha");
    assert_ne!(copied[1], [128, 128, 128, 255]);
}

#[test]
fn cross_target_filter_copies_source_flag_to_target_and_in_place_keeps_it() {
    let px = run_with(4, 4, |gfx, t| {
        gfx.on_event(&call(
            2,
            "CGACT",
            vec![
                arg(t, "CGACT", "ID", Value::Str(b"SRC".to_vec())),
                arg(t, "CGACT", "ID2", Value::Str(b"DST".to_vec())),
                arg(t, "CGACT", "X", Value::Int(0)),
                arg(t, "CGACT", "Y", Value::Int(0)),
                arg(t, "CGACT", "X2", Value::Int(3)),
                arg(t, "CGACT", "Y2", Value::Int(3)),
                arg(t, "CGACT", "REVERSE", Value::Int(1)),
            ],
        ));
        let dst = LayerId::new(b":/W0/DST");
        assert!(
            gfx.tree.layer(&dst).unwrap().alpha_aware,
            "cross-target filter must copy flag7e"
        );
        let src = LayerId::new(b":/W0/SRC");
        assert_eq!(gfx.tree.layer(&src).unwrap().alpha, 256);
        assert_eq!(gfx.tree.layer(&src).unwrap().transform.x, 0.0);
    });
    assert_eq!(
        px[0],
        [10, 120, 40, 255],
        "inverted PNG snapshot still composites with pixel alpha"
    );
}
