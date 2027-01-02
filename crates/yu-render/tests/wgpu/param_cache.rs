use std::sync::Arc;

use yu_gfx::CompositorFrame;
use yu_gfx::ImageAction;
use yu_gfx::LayerId;
use yu_gfx::SizeU32;
use yu_gfx::TextureRef;
use yu_gfx::Viewport;
use yu_gfx::op::ImageOpInput;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::table::ParamTable;
use yu_model::tables::YscmTable;
use yu_render::core::TextureStore;
use yu_vfs::MemSource;

fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut png = Vec::new();
    let mut encoder = rusty_png::Encoder::new(&mut png, width, height);
    encoder.set_color(rusty_png::ColorType::Rgba);
    encoder.set_depth(rusty_png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(rgba).unwrap();
    writer.finish().unwrap();
    png
}

fn fixture() -> (
    Option<yu_render::wgpu::WgpuRenderer>,
    GfxState,
    Vec<std::rc::Rc<yu_gfx::surface::Texture>>,
) {
    let Some(ctx) = crate::support::test_gpu_context() else {
        return (None, empty_state(), Vec::new());
    };
    let a_rgba: Vec<u8> = (0..16u8)
        .flat_map(|i| [i * 12 + 40, 200 - i * 8, 90 + i * 5, 220])
        .collect();
    let b_rgba: Vec<u8> = (0..16u8)
        .flat_map(|i| [240 - i * 10, i * 9 + 30, i * 3 + 20, 180])
        .collect();
    let mut source = MemSource::new();
    source.insert(b"a.png", encode_png(4, 4, &a_rgba)).unwrap();
    source.insert(b"b.png", encode_png(4, 4, &b_rgba)).unwrap();
    let textures = TextureStore::new(Box::new(source), vec![yu_gfx::ImageFormat::Png]);
    let renderer = yu_render::wgpu::WgpuRenderer::new_with_context(textures, ctx).ok();

    let mut state = empty_state();
    let assets = state.assets.resident_assets();
    let mut keepalive = Vec::new();
    for (key, rgba) in [(b"a.png".as_slice(), &a_rgba), (b"b.png".as_slice(), &b_rgba)] {
        let tex = std::rc::Rc::new(yu_gfx::surface::Texture {
            width: 4,
            height: 4,
            rgba: rgba.clone(),
        });
        assets.publish(std::rc::Rc::from(key), &tex);
        keepalive.push(tex);
    }
    let size = Some(SizeU32 { width: 4, height: 4 });
    state.create_image(
        &LayerId::new(b":/W0/A"),
        TextureRef::Asset(Arc::from(&b"a.png"[..])),
        size,
    );
    state.create_image(
        &LayerId::new(b":/W0/B"),
        TextureRef::Asset(Arc::from(&b"b.png"[..])),
        size,
    );
    (renderer, state, keepalive)
}

fn empty_state() -> GfxState {
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: Vec::new(),
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    GfxState::new(table, GfxConfig::new(Viewport::new(64, 64)))
}

fn act(state: &mut GfxState, name: &str, action: ImageAction, target: bool, set: Option<i64>) {
    state.cgact_image(ImageOpInput {
        name,
        action,
        source: LayerId::new(b":/W0/A"),
        target: target.then(|| LayerId::new(b":/W0/B")),
        set: set.map(yu_gfx::layer::EngineValue::Int),
        set2: None,
        set_str: None,
        sx: None,
        sy: None,
        x: None,
        y: None,
        x2: None,
        y2: None,
        region_from_fixed: false,
    });
}

fn render_screen(renderer: &mut yu_render::wgpu::WgpuRenderer, state: &GfxState) -> (Vec<u8>, u64) {
    let frame: CompositorFrame = state.frame();
    let out = renderer.render_frame(&frame).expect("render frame");
    let stats = out.stats.clone();
    (out.surface.rgba.clone(), stats.bind_groups_created)
}

#[test]
fn param_bind_groups_are_cached_across_identical_frames() {
    let (Some(mut renderer), mut state, _keepalive) = fixture() else {
        return;
    };
    act(&mut state, "BLUR", ImageAction::Other("blur"), true, Some(1));

    let (first_px, created_1) = render_screen(&mut renderer, &state);
    let (second_px, created_2) = render_screen(&mut renderer, &state);
    let (third_px, created_3) = render_screen(&mut renderer, &state);

    assert_eq!(first_px, second_px);
    assert_eq!(first_px, third_px);
    assert_eq!(
        created_1, created_2,
        "second identical frame must reuse parameter bind groups"
    );
    assert_eq!(
        created_2, created_3,
        "third identical frame must reuse parameter bind groups"
    );

    act(&mut state, "BLUR", ImageAction::Other("blur"), true, Some(4));
    let (changed_px, created_changed) = render_screen(&mut renderer, &state);
    assert_ne!(
        first_px, changed_px,
        "different blur radius must produce different pixels"
    );
    assert!(
        created_changed > created_3,
        "different parameter values must create a distinct bind group"
    );
}

#[test]
fn merge_bind_group_cache_distinguishes_source_and_target_textures() {
    let (Some(mut renderer), mut state, _keepalive) = fixture() else {
        return;
    };
    act(&mut state, "MERGE2", ImageAction::Merge2, true, Some(128));
    let (first_px, created_1) = render_screen(&mut renderer, &state);
    let (second_px, created_2) = render_screen(&mut renderer, &state);
    assert_eq!(first_px, second_px);
    assert_eq!(created_1, created_2);

    state.create_image(
        &LayerId::new(b":/W0/C"),
        TextureRef::SolidBlack1x1,
        Some(SizeU32 { width: 4, height: 4 }),
    );
    state.cgact_image(ImageOpInput {
        name: "MERGE2",
        action: ImageAction::Merge2,
        source: LayerId::new(b":/W0/C"),
        target: Some(LayerId::new(b":/W0/B")),
        set: Some(yu_gfx::layer::EngineValue::Int(255)),
        set2: None,
        set_str: None,
        sx: None,
        sy: None,
        x: None,
        y: None,
        x2: None,
        y2: None,
        region_from_fixed: false,
    });
    let (swapped_px, _) = render_screen(&mut renderer, &state);
    assert_ne!(
        first_px, swapped_px,
        "different texture ids must not hit the cached bind group"
    );
}
