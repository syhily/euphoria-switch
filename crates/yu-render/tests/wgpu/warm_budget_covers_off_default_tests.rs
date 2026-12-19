#![cfg(feature = "backend-wgpu")]
use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::CopyKind;
use yu_gfx::CopyOp;
use yu_gfx::CopyRegion;
use yu_gfx::CopySource;
use yu_gfx::CopyTiming;
use yu_gfx::LayerId;
use yu_gfx::Op;
use yu_gfx::OpStatus;
use yu_gfx::Pass;
use yu_gfx::PassTarget;
use yu_gfx::TextureRef;
use yu_gfx::Viewport;
use yu_render::core::TextureStore;
use yu_render::wgpu::WgpuRenderer;
use yu_vfs::Codec;
use yu_vfs::MemSource;

#[test]
fn warm_budget_covers_off_default_saturation_and_overflow() {
    use std::time::Duration;
    assert!(!WgpuRenderer::warm_time_allowed(0, Duration::ZERO));
    assert!(WgpuRenderer::warm_time_allowed(2_000, Duration::from_micros(1_999)));
    assert!(!WgpuRenderer::warm_time_allowed(2_000, Duration::from_micros(2_000)));
    assert!(!WgpuRenderer::warm_time_allowed(2_000, Duration::from_micros(2_001)));
    assert!(WgpuRenderer::warm_bytes_allowed(usize::MAX, 4));
    assert!(WgpuRenderer::warm_bytes_allowed(4, 4));
    assert!(!WgpuRenderer::warm_bytes_allowed(4, 5));
    assert!(!WgpuRenderer::warm_bytes_allowed(0, 1));
}

#[test]
fn warm_upload_off_and_oversize_skip_real_requests() {
    let mut renderer = test_renderer();
    renderer.textures.set_prefetch_enabled(true);
    renderer.tuning.warm_upload_budget_us = 0;
    renderer.queue_warm_uploads(vec![b"asset".to_vec()]);
    assert!(renderer.warm_uploads.is_empty());
    assert_eq!(renderer.warm_requests.len(), 0);

    renderer.textures.insert_rgba(b"asset", 2, 2, vec![0; 16]);
    renderer.tuning.warm_upload_budget_us = 2_000;
    renderer.tuning.warm_upload_max_bytes = 4;
    renderer.queue_warm_uploads(vec![b"asset".to_vec()]);
    renderer.warm_one_texture();
    assert!(renderer.warm_uploads.is_empty());
    assert!(renderer.gpu_textures.asset_id(b"asset").is_none());
}

pub fn test_renderer() -> WgpuRenderer {
    let textures = TextureStore::new(Box::new(MemSource::new(Codec::Cp932)), Codec::Cp932, Vec::new());
    WgpuRenderer::new(textures).unwrap()
}

pub fn copy(id: u64) -> Pass {
    let dest = LayerId::new(format!("copy-{id}"));
    Pass {
        target: PassTarget::Texture(dest.clone()),
        clear: None,
        ops: vec![Op::Copy(CopyOp {
            seq: id,
            id: CopyId(id),
            kind: CopyKind::Copy2,
            source: CopySource::Screen(LayerId::new("screen")),
            source_texture: None,
            dest_texture_before: None,
            blank_if_source_missing: false,
            texts: Vec::new(),
            dest,
            region: CopyRegion::Full,
            timing: CopyTiming::CommandCurrent,
            status: OpStatus::Executable,
        })],
    }
}

#[test]
#[ignore = "requires a GPU adapter"]
fn copy_keeps_group_pixels_after_group_is_redrawn() {
    let mut renderer = test_renderer();
    let mut frame = CompositorFrame::new(1, Viewport::new(4, 2));
    let group = LayerId::new("group");
    let red = [255, 0, 0, 255];
    let blue = [0, 0, 255, 255];
    let mut pass = copy(1);
    let Op::Copy(op) = &mut pass.ops[0] else { unreachable!() };
    op.source = CopySource::Group(group.clone());
    frame.passes = vec![
        Pass {
            target: PassTarget::Offscreen(group),
            clear: Some(Clear::explicit(red)),
            ops: vec![],
        },
        pass,
    ];
    renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(renderer.read_snapshot(CopyId(1)).unwrap().rgba, red.repeat(8));
    frame.frame += 1;
    frame.passes[0].clear = Some(Clear::explicit(blue));
    renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(renderer.read_snapshot(CopyId(1)).unwrap().rgba, red.repeat(8));
}

#[test]
#[ignore = "requires a GPU adapter"]
fn copy_keeps_deferred_crop_after_same_size_asset_update() {
    let mut renderer = test_renderer();
    renderer.set_defer_snapshots(true);
    let mut frame = CompositorFrame::new(1, Viewport::new(4, 2));
    let key = b"live";
    let red = [255, 0, 0, 255];
    let blue = [0, 0, 255, 255];
    let mut pass = copy(1);
    let Op::Copy(op) = &mut pass.ops[0] else { unreachable!() };
    op.source = CopySource::Layer(LayerId::new("source"));
    op.source_texture = Some(TextureRef::Asset(key.to_vec()));
    let mut full = pass.clone();
    let Op::Copy(op) = &mut full.ops[0] else { unreachable!() };
    op.id = CopyId(2);
    op.seq = 2;
    op.dest = LayerId::new("live-dest");
    full.target = PassTarget::Texture(op.dest.clone());
    let Op::Copy(op) = &mut pass.ops[0] else { unreachable!() };
    op.region = CopyRegion::Partial {
        x: Some(1),
        y: Some(0),
        x2: Some(2),
        y2: Some(0),
    };
    frame.passes.push(pass);
    renderer.textures_mut().insert_rgba(key, 4, 2, red.repeat(8));
    renderer.render_frame_streaming(&frame).unwrap();
    assert!(renderer.read_snapshot(CopyId(1)).is_none());
    frame.frame += 1;
    frame.passes.push(full);
    renderer.textures_mut().insert_rgba(key, 4, 2, blue.repeat(8));
    renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(renderer.read_snapshot(CopyId(2)).unwrap().rgba, blue.repeat(8));
    frame.frame += 1;
    frame.text_revisions.insert(LayerId::new("copy-1"), 1);
    renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(renderer.read_snapshot(CopyId(1)).unwrap().rgba, red.repeat(2));
}

#[test]
#[ignore = "requires a GPU adapter"]
fn copy_keeps_pixels_after_same_size_asset_update() {
    let mut renderer = test_renderer();
    let mut frame = CompositorFrame::new(1, Viewport::new(4, 2));
    let key = b"live";
    let red = [255, 0, 0, 255];
    let blue = [0, 0, 255, 255];
    let asset_copy = |id| {
        let mut pass = copy(id);
        let Op::Copy(op) = &mut pass.ops[0] else { unreachable!() };
        op.source = CopySource::Layer(LayerId::new("source"));
        op.source_texture = Some(TextureRef::Asset(key.to_vec()));
        pass
    };
    renderer.textures_mut().insert_rgba(key, 4, 2, red.repeat(8));
    frame.passes.push(asset_copy(1));
    renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(renderer.read_snapshot(CopyId(1)).unwrap().rgba, red.repeat(8));
    frame.frame += 1;
    renderer.textures_mut().insert_rgba(key, 4, 2, blue.repeat(8));
    frame.passes.push(asset_copy(2));
    renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(renderer.read_snapshot(CopyId(2)).unwrap().rgba, blue.repeat(8));
    assert_eq!(renderer.read_snapshot(CopyId(1)).unwrap().rgba, red.repeat(8));
}

#[test]
#[ignore = "requires a GPU adapter"]
fn warm_uploads_refill_after_worker_queue_saturates() {
    let mut png = Vec::new();
    let mut encoder = rusty_png::Encoder::new(&mut png, 1, 1);
    encoder.set_color(rusty_png::ColorType::Rgba);
    encoder.set_depth(rusty_png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[1, 2, 3, 255]).unwrap();
    writer.finish().unwrap();
    let mut source = MemSource::new(Codec::Cp932);
    let keys: Vec<_> = (0..45).map(|i| format!("ui/{i}").into_bytes()).collect();
    for key in &keys {
        source.insert(&[key.as_slice(), b".png"].concat(), png.clone()).unwrap();
    }
    let mut textures = TextureStore::new(Box::new(source), Codec::Cp932, vec![yu_gfx::ImageFormat::Png]);
    textures.set_prefetch_enabled(true);
    let mut renderer = WgpuRenderer::new(textures).unwrap();
    renderer.queue_warm_uploads(keys.clone());
    let mut frame = CompositorFrame::new(0, Viewport::new(4, 1));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !renderer.warm_uploads.is_empty() && std::time::Instant::now() < deadline {
        frame.frame += 1;
        renderer.render_frame_streaming(&frame).unwrap();
        assert!(renderer.render_phases().uploads <= 1);
    }
    assert_eq!(
        keys.iter()
            .filter(|k| renderer.gpu_textures.asset_id(k).is_some())
            .count(),
        keys.len()
    );
}
