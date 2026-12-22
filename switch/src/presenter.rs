mod init;
use yu_engine::engine::Engine;
use yu_render::wgpu::GpuContext;
use yu_render::wgpu::presenter::PresentOverlay;
use yu_render::wgpu::presenter::WindowPresenter;

use crate::cursor_overlay::CursorGeometry;
use crate::cursor_overlay::overlay_viewport;
use crate::gpu::ARROW_BASE_HEIGHT;
use crate::gpu::ARROW_HOTSPOT_X;
use crate::gpu::ARROW_HOTSPOT_Y;
use crate::gpu::ARROW_SRC_H;
use crate::gpu::ARROW_SRC_W;
use crate::gpu::HAND_BASE_HEIGHT;
use crate::gpu::HAND_HOTSPOT_X;
use crate::gpu::HAND_HOTSPOT_Y;
use crate::gpu::HAND_SRC_H;
use crate::gpu::HAND_SRC_W;
use crate::gpu::NxWindow;

pub struct GpuPresenter {
    pub(crate) window: WindowPresenter,
    pub(crate) device: wgpu::Device,
    pub(crate) pointer_pipeline: wgpu::RenderPipeline,
    pub(crate) _arrow: wgpu::Texture,
    pub(crate) _arrow_view: wgpu::TextureView,
    pub(crate) arrow_bind: wgpu::BindGroup,
    pub(crate) _hand: wgpu::Texture,
    pub(crate) _hand_view: wgpu::TextureView,
    pub(crate) hand_bind: wgpu::BindGroup,
}

impl GpuPresenter {
    pub fn requires_frame_pacing(&self) -> bool {
        self.window.config.present_mode != wgpu::PresentMode::Fifo
    }

    pub fn needs_resize(&self) -> bool {
        let (width, height) = NxWindow::size();
        self.window.config.width != width || self.window.config.height != height
    }

    pub fn present(
        &mut self,
        ctx: &GpuContext,
        engine: &Engine,
        cursor: (i64, i64),
        hand: bool,
        visible: bool,
    ) -> Result<(), String> {
        let (size_w, size_h) = NxWindow::size();
        self.window.resize(&self.device, size_w, size_h);
        let Some(screen) = engine.wgpu_renderer().and_then(|r| r.screen_target()) else {
            return Ok(());
        };
        let (_, width, height, _) = screen;
        let out_w = self.window.config.width;
        let out_h = self.window.config.height;
        let pointer_pipeline = &self.pointer_pipeline;
        let pointer_bind = if hand { &self.hand_bind } else { &self.arrow_bind };
        let pointer_quad = if visible {
            let (src_w, src_h, base_height, hotspot) = if hand {
                (
                    HAND_SRC_W,
                    HAND_SRC_H,
                    HAND_BASE_HEIGHT,
                    (HAND_HOTSPOT_X, HAND_HOTSPOT_Y),
                )
            } else {
                (
                    ARROW_SRC_W,
                    ARROW_SRC_H,
                    ARROW_BASE_HEIGHT,
                    (ARROW_HOTSPOT_X, ARROW_HOTSPOT_Y),
                )
            };
            let geometry = CursorGeometry {
                src_w,
                src_h,
                base_height,
                hotspot,
            };
            Some(overlay_viewport(geometry, (out_w, out_h), (width, height), cursor))
        } else {
            None
        };
        let overlay = pointer_quad.map(|(x, y, w, h)| PresentOverlay {
            pipeline: pointer_pipeline,
            bind_group: pointer_bind,
            viewport: Some((x, y, w, h)),
        });
        self.window.present_with_overlay(ctx, Some(screen), true, overlay)?;
        Ok(())
    }
}
