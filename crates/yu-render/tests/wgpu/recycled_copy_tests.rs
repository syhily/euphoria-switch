#![cfg(feature = "backend-wgpu")]

use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::CopyRegion;
use yu_gfx::CopySource;
use yu_gfx::LayerId;
use yu_gfx::Op;
use yu_gfx::Pass;
use yu_gfx::PassTarget;
use yu_gfx::ScreenSnapshot;
use yu_gfx::TextureRef;
use yu_gfx::Viewport;
use yu_render::wgpu::textures::Vertex;

use crate::support::copy;
use crate::support::test_renderer;

#[test]
fn recycled_copy_clears_uncovered_pixels() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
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
    let Op::Copy(op) = &mut crop.ops[0] else { unreachable!() };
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
fn deferred_crops_share_only_identical_pixels() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let mut renderer = test_renderer();
    renderer.set_defer_snapshots(true);
    let mut frame = CompositorFrame::new(0, Viewport::new(4, 1));
    frame.clear = Clear::explicit([255, 0, 0, 255]);
    renderer.render_frame_streaming(&frame).unwrap();
    frame.frame = 1;
    frame.passes.push(copy(1));
    for id in 2..=5 {
        let mut pass = copy(id);
        let Op::Copy(op) = &mut pass.ops[0] else { unreachable!() };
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
        frame.text_revisions.insert(LayerId::new(format!("copy-{id}")), 1);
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
fn screen_copies_freeze_before_redraw_and_resize() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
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
        std::rc::Rc::new(ScreenSnapshot {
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
    assert_eq!(renderer.read_snapshot(CopyId(1)).unwrap().rgba, red.repeat(32));
    assert_eq!(renderer.read_snapshot(CopyId(2)).unwrap().rgba, blue.repeat(32));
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
    assert_eq!(renderer.read_snapshot(CopyId(2)).unwrap().rgba, blue.repeat(32));
    assert_eq!(renderer.read_snapshot(CopyId(3)).unwrap().rgba, blue.repeat(32));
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
