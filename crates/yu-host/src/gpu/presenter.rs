mod init;
use yu_engine::engine::Engine;
use yu_render::wgpu::GpuContext;

use crate::gpu::ARROW_BASE_HEIGHT;
use crate::gpu::ARROW_HOTSPOT_X;
use crate::gpu::ARROW_HOTSPOT_Y;
use crate::gpu::ARROW_PIXELS;
use crate::gpu::ARROW_ROW_BYTES;
use crate::gpu::ARROW_SRC_H;
use crate::gpu::ARROW_SRC_W;
use crate::gpu::HAND_BASE_HEIGHT;
use crate::gpu::HAND_HOTSPOT_X;
use crate::gpu::HAND_HOTSPOT_Y;
use crate::gpu::HAND_PIXELS;
use crate::gpu::HAND_ROW_BYTES;
use crate::gpu::HAND_SRC_H;
use crate::gpu::HAND_SRC_W;
use crate::gpu::NxWindow;
use crate::gpu::SHADER;
use crate::gpu::pointer_rect;
use crate::gpu::pointer_texture;
use crate::gpu::present_pipeline;
use crate::viewport::fit_viewport;

pub struct GpuPresenter {
    pub(crate) surface: wgpu::Surface<'static>,
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) config: wgpu::SurfaceConfiguration,
    pub(crate) screen_pipeline: wgpu::RenderPipeline,
    pub(crate) pointer_pipeline: wgpu::RenderPipeline,
    pub(crate) layout: wgpu::BindGroupLayout,
    pub(crate) sampler: wgpu::Sampler,
    pub(crate) screen_view: Option<wgpu::TextureView>,
    pub(crate) screen_bind: Option<wgpu::BindGroup>,
    pub(crate) bound_screen: Option<u64>,
    pub(crate) _arrow: wgpu::Texture,
    pub(crate) _arrow_view: wgpu::TextureView,
    pub(crate) arrow_bind: wgpu::BindGroup,
    pub(crate) _hand: wgpu::Texture,
    pub(crate) _hand_view: wgpu::TextureView,
    pub(crate) hand_bind: wgpu::BindGroup,
}
impl GpuPresenter {
    pub fn requires_frame_pacing(&self) -> bool {
        self.config.present_mode != wgpu::PresentMode::Fifo
    }
    pub fn present(&mut self, engine: &Engine, cursor: (i64, i64), hand: bool, visible: bool) -> Result<(), String> {
        let renderer = engine
            .wgpu_renderer()
            .ok_or_else(|| "wgpu renderer is unavailable".to_string())?;
        let (screen_id, width, height, texture) = renderer
            .screen_target()
            .ok_or_else(|| "screen texture is unavailable".to_string())?;
        let size = NxWindow::size();
        if size != (self.config.width, self.config.height) {
            self.config.width = size.0;
            self.config.height = size.1;
            self.surface.configure(&self.device, &self.config);
        }
        if self.bound_screen != Some(screen_id) || self.screen_bind.is_none() {
            let view = texture.create_view(&Default::default());
            self.screen_bind = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Switch screen bind group"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            }));
            self.screen_view = Some(view);
            self.bound_screen = Some(screen_id);
        }
        use wgpu::CurrentSurfaceTexture;

        let frame = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(frame) | CurrentSurfaceTexture::Suboptimal(frame) => frame,
            CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                match self.surface.get_current_texture() {
                    CurrentSurfaceTexture::Success(frame) | CurrentSurfaceTexture::Suboptimal(frame) => frame,
                    CurrentSurfaceTexture::Timeout => return Ok(()),
                    other => return Err(format!("reacquire Switch frame failed: {other:?}")),
                }
            }
            CurrentSurfaceTexture::Timeout => return Ok(()),
            other => return Err(format!("acquire Switch frame failed: {other:?}")),
        };
        let target = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Switch present encoder"),
        });
        let viewport = fit_viewport(self.config.width, self.config.height, width.max(1), height.max(1));
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Switch present pass"),
                multiview_mask: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.screen_pipeline);
            if let Some(screen) = &self.screen_bind {
                pass.set_bind_group(0, screen, &[]);
                pass.set_viewport(viewport.0, viewport.1, viewport.2, viewport.3, 0.0, 1.0);
                pass.draw(0..3, 0..1);
            }
            if visible {
                let (bind, src_w, src_h, base_height, hotspot) = if hand {
                    (
                        &self.hand_bind,
                        HAND_SRC_W,
                        HAND_SRC_H,
                        HAND_BASE_HEIGHT,
                        (HAND_HOTSPOT_X, HAND_HOTSPOT_Y),
                    )
                } else {
                    (
                        &self.arrow_bind,
                        ARROW_SRC_W,
                        ARROW_SRC_H,
                        ARROW_BASE_HEIGHT,
                        (ARROW_HOTSPOT_X, ARROW_HOTSPOT_Y),
                    )
                };
                let pointer_height = (self.config.height as f32 * base_height / 720.0).clamp(20.0, 34.0);
                let (x, y, pointer_width, pointer_height) = pointer_rect(
                    self.config.width,
                    self.config.height,
                    width,
                    height,
                    cursor,
                    src_w,
                    src_h,
                    pointer_height,
                    hotspot,
                );
                pass.set_pipeline(&self.pointer_pipeline);
                pass.set_bind_group(0, bind, &[]);
                pass.set_viewport(x, y, pointer_width, pointer_height, 0.0, 1.0);
                pass.draw(0..3, 0..1);
            }
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
        Ok(())
    }
}
