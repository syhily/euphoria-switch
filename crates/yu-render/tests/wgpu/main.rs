#![cfg(feature = "backend-wgpu")]
use std::sync::Arc;
use yu_gfx::{CompositorFrame, CopyId, Viewport};
use yu_render::core::TextureStore;
use yu_render::wgpu::textures::Vertex;
use yu_render::wgpu::WgpuRenderer;
mod device;
mod pipelines;
mod readback;
mod text_gpu;

use yu_gfx::{
    Clear, CopyKind, CopyOp, CopyRegion, CopySource, CopyTiming, LayerId, Op, OpStatus, Pass,
    PassTarget, ScreenSnapshot, TextureRef,
};
use yu_vfs::{Codec, MemSource};

#[test]
fn warm_budget_covers_off_default_saturation_and_overflow() {
    use std::time::Duration;
    assert!(!WgpuRenderer::warm_time_allowed(0, Duration::ZERO));
    assert!(WgpuRenderer::warm_time_allowed(
        2_000,
        Duration::from_micros(1_999)
    ));
    assert!(!WgpuRenderer::warm_time_allowed(
        2_000,
        Duration::from_micros(2_000)
    ));
    assert!(!WgpuRenderer::warm_time_allowed(
        2_000,
        Duration::from_micros(2_001)
    ));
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

fn test_renderer() -> WgpuRenderer {
    let textures = TextureStore::new(
        Box::new(MemSource::new(Codec::Cp932)),
        Codec::Cp932,
        Vec::new(),
    );
    WgpuRenderer::new(textures).unwrap()
}

fn copy(id: u64) -> Pass {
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
    let Op::Copy(op) = &mut pass.ops[0] else {
        unreachable!()
    };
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
    assert_eq!(
        renderer.read_snapshot(CopyId(1)).unwrap().rgba,
        red.repeat(8)
    );
    frame.frame += 1;
    frame.passes[0].clear = Some(Clear::explicit(blue));
    renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(
        renderer.read_snapshot(CopyId(1)).unwrap().rgba,
        red.repeat(8)
    );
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
    let Op::Copy(op) = &mut pass.ops[0] else {
        unreachable!()
    };
    op.source = CopySource::Layer(LayerId::new("source"));
    op.source_texture = Some(TextureRef::Asset(key.to_vec()));
    let mut full = pass.clone();
    let Op::Copy(op) = &mut full.ops[0] else {
        unreachable!()
    };
    op.id = CopyId(2);
    op.seq = 2;
    op.dest = LayerId::new("live-dest");
    full.target = PassTarget::Texture(op.dest.clone());
    let Op::Copy(op) = &mut pass.ops[0] else {
        unreachable!()
    };
    op.region = CopyRegion::Partial {
        x: Some(1),
        y: Some(0),
        x2: Some(2),
        y2: Some(0),
    };
    frame.passes.push(pass);
    renderer
        .textures_mut()
        .insert_rgba(key, 4, 2, red.repeat(8));
    renderer.render_frame_streaming(&frame).unwrap();
    assert!(renderer.read_snapshot(CopyId(1)).is_none());
    frame.frame += 1;
    frame.passes.push(full);
    renderer
        .textures_mut()
        .insert_rgba(key, 4, 2, blue.repeat(8));
    renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(
        renderer.read_snapshot(CopyId(2)).unwrap().rgba,
        blue.repeat(8)
    );
    frame.frame += 1;
    frame.text_revisions.insert(LayerId::new("copy-1"), 1);
    renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(
        renderer.read_snapshot(CopyId(1)).unwrap().rgba,
        red.repeat(2)
    );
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
        let Op::Copy(op) = &mut pass.ops[0] else {
            unreachable!()
        };
        op.source = CopySource::Layer(LayerId::new("source"));
        op.source_texture = Some(TextureRef::Asset(key.to_vec()));
        pass
    };
    renderer
        .textures_mut()
        .insert_rgba(key, 4, 2, red.repeat(8));
    frame.passes.push(asset_copy(1));
    renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(
        renderer.read_snapshot(CopyId(1)).unwrap().rgba,
        red.repeat(8)
    );
    frame.frame += 1;
    renderer
        .textures_mut()
        .insert_rgba(key, 4, 2, blue.repeat(8));
    frame.passes.push(asset_copy(2));
    renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(
        renderer.read_snapshot(CopyId(2)).unwrap().rgba,
        blue.repeat(8)
    );
    assert_eq!(
        renderer.read_snapshot(CopyId(1)).unwrap().rgba,
        red.repeat(8)
    );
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
        source
            .insert(&[key.as_slice(), b".png"].concat(), png.clone())
            .unwrap();
    }
    let mut textures = TextureStore::new(
        Box::new(source),
        Codec::Cp932,
        vec![yu_gfx::ImageFormat::Png],
    );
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

#[test]
#[ignore = "requires a GPU adapter"]
fn recycled_copy_clears_uncovered_pixels() {
    let mut renderer = test_renderer();
    renderer.set_defer_snapshots(false);
    let mut frame = CompositorFrame::new(0, Viewport::new(4, 1));
    frame.clear = Clear::explicit([255, 0, 0, 255]);
    renderer.render_frame_streaming(&frame).unwrap();
    frame.frame = 1;
    frame.passes.push(copy(1));
    renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(
        renderer.read_snapshot(CopyId(1)).unwrap().rgba,
        [255, 0, 0, 255].repeat(4)
    );
    renderer.refresh_snapshot_registry();
    frame.frame = 2;
    frame.clear = Clear::explicit([0, 255, 255, 255]);
    frame.passes.clear();
    renderer.render_frame(&frame).unwrap();
    let held = renderer.surface_stats();
    assert_eq!((held.pending, held.pooled), (0, 0));
    assert_eq!(renderer.texture_inventory().registered_versions, 1);
    renderer.refresh_snapshot_registry();
    frame.frame = 3;
    renderer.render_frame_streaming(&frame).unwrap();
    let retired = renderer.surface_stats();
    assert_eq!((retired.pending, retired.pooled), (1, 0));
    assert!(retired.retirement_submitted > 0);
    renderer
        .context()
        .device
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    frame.frame = 4;
    let mut crop = copy(2);
    let Op::Copy(op) = &mut crop.ops[0] else {
        unreachable!()
    };
    op.region = CopyRegion::Partial {
        x: Some(2),
        y: Some(0),
        x2: Some(5),
        y2: Some(0),
    };
    frame.passes.push(crop);
    renderer.render_frame(&frame).unwrap();
    let recycled = renderer.surface_stats();
    assert_eq!(recycled.last_recycled, retired.retirement_submitted);
    assert!(recycled.retirement_completed >= recycled.last_recycled);
    assert_eq!(recycled.reused, 1);
    assert_eq!(recycled.created, 0);
    let mut expected = [0, 255, 255, 255].repeat(2);
    expected.resize(16, 0);
    assert_eq!(renderer.read_snapshot(CopyId(2)).unwrap().rgba, expected);
}

#[test]
#[ignore = "requires a GPU adapter"]
fn deferred_crops_share_only_identical_pixels() {
    let mut renderer = test_renderer();
    renderer.set_defer_snapshots(true);
    let mut frame = CompositorFrame::new(0, Viewport::new(4, 1));
    frame.clear = Clear::explicit([255, 0, 0, 255]);
    renderer.render_frame_streaming(&frame).unwrap();
    frame.frame = 1;
    frame.passes.push(copy(1));
    for id in 2..=5 {
        let mut pass = copy(id);
        let Op::Copy(op) = &mut pass.ops[0] else {
            unreachable!()
        };
        op.source = CopySource::Layer(LayerId::new(format!("alias-{id}")));
        op.source_texture = Some(TextureRef::Snapshot(CopyId(1)));
        op.region = CopyRegion::Partial {
            x: Some(0),
            y: Some(0),
            x2: Some(if id == 5 { 1 } else { 0 }),
            y2: Some(0),
        };
        frame.passes.push(pass);
    }
    renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(renderer.targets.deferred_ids().len(), 4);
    frame.frame = 2;
    for id in 2..=5 {
        frame
            .text_revisions
            .insert(LayerId::new(format!("copy-{id}")), 1);
    }
    renderer.render_frame_streaming(&frame).unwrap();
    for id in 2..=5 {
        let crop = renderer.read_snapshot(CopyId(id)).unwrap();
        let expected = [255, 0, 0, 255].repeat(if id == 5 { 2 } else { 1 });
        assert_eq!(crop.rgba, expected);
    }
    assert_eq!(renderer.render_phases().copy_count, 2);
}

#[test]
#[ignore = "requires a GPU adapter"]
fn screen_copies_freeze_before_redraw_and_resize() {
    let mut renderer = test_renderer();
    let mut reader = renderer.snapshot_source();
    let mut frame = CompositorFrame::new(0, Viewport::new(8, 4));
    let red = [255, 0, 0, 255];
    let blue = [0, 0, 255, 255];
    frame.clear = Clear::explicit(red);
    let first = renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(reader.read_screen().unwrap().rgba, red.repeat(32));
    frame.frame = 1;
    frame.clear = Clear::explicit(blue);
    frame.passes = vec![copy(1), copy(2)];
    frame.screen_snapshots.insert(
        CopyId(2),
        Arc::new(ScreenSnapshot {
            layers: Vec::new(),
            passes: vec![Pass {
                target: PassTarget::Screen,
                ops: Vec::new(),
                clear: Some(frame.clear),
            }],
            text_draws: Default::default(),
            text_revisions: Default::default(),
            text_layout: None,
            snapshot_textures: Default::default(),
            layer_ids: Default::default(),
            contract_key: 1,
            frame: 1,
        }),
    );
    let second = renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(first.screen_id, second.screen_id);
    assert_eq!(
        renderer.read_snapshot(CopyId(1)).unwrap().rgba,
        red.repeat(32)
    );
    assert_eq!(
        renderer.read_snapshot(CopyId(2)).unwrap().rgba,
        blue.repeat(32)
    );
    assert_eq!(reader.read_screen().unwrap().rgba, blue.repeat(32));
    let copies = renderer.render_phases().copy_count;
    frame.frame = 2;
    frame.viewport = Viewport::new(4, 2);
    frame.clear = Clear::explicit(red);
    frame.passes.push(copy(3));
    let mut cropped = copy(4);
    let Op::Copy(op) = &mut cropped.ops[0] else {
        unreachable!()
    };
    op.region = CopyRegion::Partial {
        x: Some(1),
        y: Some(0),
        x2: Some(2),
        y2: Some(0),
    };
    frame.passes.push(cropped);
    frame
        .screen_snapshots
        .insert(CopyId(4), frame.screen_snapshots[&CopyId(2)].clone());
    renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(
        renderer.read_snapshot(CopyId(2)).unwrap().rgba,
        blue.repeat(32)
    );
    assert_eq!(
        renderer.read_snapshot(CopyId(3)).unwrap().rgba,
        blue.repeat(32)
    );
    let crop = renderer.read_snapshot(CopyId(4)).unwrap();
    assert_eq!((crop.width, crop.height), (2, 1));
    assert_eq!(crop.rgba, red.repeat(2));
    assert_eq!(reader.read_screen().unwrap().rgba, red.repeat(8));
    renderer.reset();
    assert!(reader.read_screen().is_none());
    assert_eq!(copies, 1);
}

#[test]
fn vertex_layout_is_tightly_packed() {
    assert_eq!(Vertex::SIZE, 20);
    let vertex = Vertex {
        position: [1.0, 2.0],
        uv: [3.0, 4.0],
        alpha: 5.0,
    };
    let bytes = bytemuck::bytes_of(&vertex);
    assert_eq!(bytes.len(), 20);
    assert_eq!(f32::from_ne_bytes(bytes[0..4].try_into().unwrap()), 1.0);
    assert_eq!(f32::from_ne_bytes(bytes[16..20].try_into().unwrap()), 5.0);
}
