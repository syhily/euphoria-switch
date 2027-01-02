#![cfg(feature = "backend-wgpu")]

use std::rc::Rc;
use std::sync::Arc;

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
use yu_gfx::Viewport;
use yu_gfx::layer::TextureRef;
use yu_gfx::op::GroupDraw;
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

fn solid(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    rgba.iter()
        .cycle()
        .take((width * height * 4) as usize)
        .copied()
        .collect()
}

fn store() -> TextureStore {
    let key: &[u8] = b"compose.png";
    let mut source = MemSource::new();
    source
        .insert(key, encode_png(16, 16, &solid(16, 16, [90, 140, 200, 255])))
        .unwrap();
    let mut store = TextureStore::new(Box::new(source), vec![yu_gfx::ImageFormat::Png]);
    store.resolve(&Arc::from(key)).unwrap();
    store
}

fn group_frame(tag: &str, group: SizeU32) -> CompositorFrame {
    let asset: Arc<[u8]> = Arc::from(&b"compose.png"[..]);
    let group_id = LayerId::new(format!("group-{tag}"));
    let layers = [
        Rc::new(Layer {
            id: LayerId::new(format!("a-{tag}")),
            seq: 0,
            z: 0,
            alpha: 256,
            blend: BlendMode::Normal,
            visible: true,
            texture: TextureRef::Asset(Arc::clone(&asset)),
            alpha_aware: true,
            ..Layer::default()
        }),
        Rc::new(Layer {
            id: LayerId::new(format!("b-{tag}")),
            seq: 1,
            z: 1,
            alpha: 200,
            blend: BlendMode::Add,
            visible: true,
            texture: TextureRef::Asset(asset),
            alpha_aware: true,
            ..Layer::default()
        }),
    ];
    let group_layer = Rc::new(Layer {
        id: group_id.clone(),
        seq: 2,
        z: 0,
        alpha: 256,
        blend: BlendMode::Normal,
        visible: true,
        kind: LayerKind::Group { size: Some(group) },
        texture: TextureRef::Offscreen(group_id.clone()),
        alpha_aware: true,
        ..Layer::default()
    });
    let mut frame = CompositorFrame::new(1, Viewport::new(64, 64));
    frame.clear = Clear::explicit([0, 0, 0, 255]);
    frame.passes.push(Pass {
        target: PassTarget::Offscreen(group_id.clone()),
        ops: vec![Op::Layer(Rc::clone(&layers[0])), Op::Layer(Rc::clone(&layers[1]))],
        clear: Some(Clear::explicit([0, 0, 0, 0])),
    });
    frame.passes.push(Pass {
        target: PassTarget::Screen,
        ops: vec![Op::Group(GroupDraw {
            layer: Rc::clone(&group_layer),
            offscreen: group_id,
        })],
        clear: Some(Clear::explicit([0, 0, 0, 255])),
    });
    frame.layers = vec![Rc::clone(&layers[0]), Rc::clone(&layers[1]), group_layer];
    frame
}

#[test]
fn exact_composer_bind_groups_release_retired_targets_and_scratch() {
    if !crate::support::gpu_adapter_available() {
        return;
    }
    let ctx = crate::support::test_gpu_context().expect("gpu adapter");
    let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(store(), ctx).unwrap();
    let baseline = renderer.texture_census();
    for (tag, group) in [
        ("small", SizeU32 { width: 24, height: 18 }),
        ("wide", SizeU32 { width: 48, height: 20 }),
        ("tall", SizeU32 { width: 20, height: 44 }),
        ("big", SizeU32 { width: 64, height: 64 }),
    ] {
        renderer.render_frame(&group_frame(tag, group)).expect("group frame");
    }
    let plain = group_frame("plain", SizeU32 { width: 8, height: 8 });
    let mut frame = CompositorFrame::new(2, Viewport::new(64, 64));
    frame.clear = Clear::explicit([0, 0, 0, 255]);
    frame.passes.push(Pass {
        target: PassTarget::Screen,
        ops: plain.layers.iter().take(2).cloned().map(Op::Layer).collect(),
        clear: Some(Clear::explicit([0, 0, 0, 255])),
    });
    frame.layers = plain.layers.iter().take(2).cloned().collect();
    renderer.render_frame(&frame).expect("plain frame");
    let census = renderer.texture_census();
    assert!(
        renderer.audit_bind_groups().is_empty(),
        "{:?}",
        renderer.audit_bind_groups()
    );
    let orphaned = census
        .hal_textures
        .saturating_sub(census.registry + census.parked + census.idle_pool);
    let baseline_orphans = baseline
        .hal_textures
        .saturating_sub(baseline.registry + baseline.parked + baseline.idle_pool);
    for (id, holders) in renderer.texture_registry() {
        assert!(
            renderer
                .texture_holders(id)
                .iter()
                .map(|holder| holder.line)
                .eq(holders.iter().map(|holder| holder.line)),
            "texture {id}: the registry names the same call sites as texture_holders"
        );
    }
    assert!(
        orphaned <= baseline_orphans + 4,
        "hal textures {orphaned} beyond the registry after the groups retired (baseline {baseline_orphans})"
    );
}
