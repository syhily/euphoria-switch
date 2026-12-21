#![cfg(feature = "backend-wgpu")]

use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::Viewport;

use crate::support::try_test_renderer;

#[test]
fn opaque_and_translucent_clears_preserve_rgb_and_force_alpha_255() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    renderer.set_defer_snapshots(false);
    let sizes = [(1u32, 1u32), (3, 1), (5, 1), (7, 1), (17, 3), (33, 2), (130, 7)];
    let clears = [
        [10, 20, 30, 255],
        [40, 50, 60, 128],
        [70, 80, 90, 0],
        [11, 12, 13, 255],
        [99, 88, 77, 254],
        [1, 2, 3, 1],
    ];
    let mut frame_idx = 0u64;
    for (width, height) in sizes {
        for clear in clears {
            frame_idx += 1;
            let mut frame = CompositorFrame::new(frame_idx, Viewport::new(width, height));
            frame.clear = Clear::explicit(clear);
            let out = renderer.render_frame(&frame).expect("render frame");
            assert_eq!((out.surface.width, out.surface.height), (width, height));
            assert_eq!(out.surface.rgba.len(), (width * height * 4) as usize);
            assert!(
                out.surface.rgba.chunks_exact(4).all(|px| px[3] == 255),
                "frame {frame_idx} alpha must all be 255"
            );
            for px in out.surface.rgba.chunks_exact(4) {
                assert_eq!(&px[..3], &clear[..3], "RGB mismatch on frame {frame_idx}");
            }
            let stream = renderer.render_frame_streaming(&frame).expect("streaming render");
            assert_eq!(stream.surface.rgba, out.surface.rgba);
            renderer.refresh_snapshot_registry();
        }
    }
}
