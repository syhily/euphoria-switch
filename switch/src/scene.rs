mod verify;

pub use verify::verify_compositor;
use yu_render::core::Surface;
use yu_render::wgpu::GpuContext;
use yu_render::wgpu::WgpuRenderer;
use yu_render::wgpu::presenter::PresentOverlay;
use yu_render::wgpu::presenter::WindowPresenter;

use crate::app_flow::SplashGate;
use crate::app_flow::surface_has_visible_content;
use crate::cursor_baked;
use crate::cursor_overlay::CursorGeometry;
use crate::cursor_overlay::SWITCH_ARROW_BASE_HEIGHT;
use crate::cursor_overlay::SWITCH_HAND_BASE_HEIGHT;
use crate::cursor_overlay::overlay_viewport_in;
use crate::dk_present::CursorArgs;
use crate::dk_present::CursorKind;
use crate::dk_present::geometry::premultiply_rgba;
use crate::viewport::Viewport;

#[cfg(target_os = "horizon")]
const LOG: &str = "sdmc:/switch/euphoria/gpu-scene.log";

#[cfg(target_os = "horizon")]
pub(crate) fn start_log() {
    let _ = std::fs::create_dir_all(crate::SWITCH_DIAG_DIR);
    let _ = std::fs::write(LOG, "opening wgpu deko3d device\n");
}

#[cfg(target_os = "horizon")]
pub(crate) fn checkpoint(message: &str) {
    use std::io::Write;

    if let Ok(mut file) = std::fs::OpenOptions::new().append(true).open(LOG) {
        let _ = writeln!(file, "{message}");
    }
}

struct Pointer {
    geometry: CursorGeometry,
    group: wgpu::BindGroup,
}

impl Pointer {
    fn new(ctx: &GpuContext, window: &WindowPresenter, geometry: CursorGeometry, pixels: &[u8], stride: u32) -> Self {
        let (width, height) = (geometry.src_w, geometry.src_h);
        let rgba = premultiply_rgba(pixels, width, height, stride as usize);
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Switch pointer"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            texture_binding_view_dimension: None,
            view_formats: &[],
        });
        ctx.queue.write_texture(
            texture.as_image_copy(),
            &rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            size,
        );
        Self {
            geometry,
            group: window.overlay_binding(ctx, &texture),
        }
    }
}

pub struct ScenePresenter {
    window: WindowPresenter,
    pointer_pipeline: wgpu::RenderPipeline,
    arrow: Pointer,
    hand: Pointer,
    previous: Option<CursorArgs>,
    previous_viewport: Option<Viewport>,
    visible: bool,
    dirty: bool,
    splash_checks: u32,
    pub ctx: GpuContext,
}

impl ScenePresenter {
    #[cfg(target_os = "horizon")]
    pub(crate) fn open() -> Result<Self, String> {
        let ctx = GpuContext::new(&yu_render::wgpu::DeviceOptions {
            backends: Some(wgpu::Backends::GL),
            instance: Some(crate::deko3d::Instance::embedded().into_wgpu()),
            limits: crate::deko3d::device_limits(),
            error_file: Some(crate::SWITCH_ERROR_FILE.into()),
            ..Default::default()
        })
        .map_err(|error| format!("Switch GPU initialization: {error}"))?;
        let surface = crate::dk_present::create_surface(&ctx.instance)?;
        Self::new(ctx, surface, crate::dk_present::window_size())
    }

    pub fn new(ctx: GpuContext, surface: wgpu::Surface<'static>, output: (u32, u32)) -> Result<Self, String> {
        let window = WindowPresenter::new(&ctx, surface, output, "Switch deko3d", 2)?;
        let pointer_pipeline = window
            .overlay_pipeline(&ctx)
            .map_err(|error| format!("pointer pipeline: {error}"))?;
        let arrow = Pointer::new(
            &ctx,
            &window,
            CursorGeometry {
                src_w: cursor_baked::ARROW_SRC_W,
                src_h: cursor_baked::ARROW_SRC_H,
                hotspot: (cursor_baked::ARROW_HOTSPOT_X, cursor_baked::ARROW_HOTSPOT_Y),
                base_height: SWITCH_ARROW_BASE_HEIGHT,
            },
            include_bytes!(concat!(env!("OUT_DIR"), "/arrow.rgba")),
            cursor_baked::ARROW_ROW_BYTES,
        );
        let hand = Pointer::new(
            &ctx,
            &window,
            CursorGeometry {
                src_w: cursor_baked::HAND_SRC_W,
                src_h: cursor_baked::HAND_SRC_H,
                hotspot: (cursor_baked::HAND_HOTSPOT_X, cursor_baked::HAND_HOTSPOT_Y),
                base_height: SWITCH_HAND_BASE_HEIGHT,
            },
            include_bytes!(concat!(env!("OUT_DIR"), "/hand.rgba")),
            cursor_baked::HAND_ROW_BYTES,
        );
        Ok(Self {
            window,
            pointer_pipeline,
            arrow,
            hand,
            previous: None,
            previous_viewport: None,
            visible: false,
            dirty: true,
            splash_checks: 0,
            ctx,
        })
    }

    pub fn splash(&mut self, surface: &Surface) -> Result<bool, String> {
        self.window
            .present_cpu_rgba(&self.ctx, &surface.rgba, surface.width, surface.height)
    }

    pub fn resume(&mut self) {
        self.dirty = true;
        self.window.reset_bindings();
    }

    pub fn present(
        &mut self,
        renderer: &WgpuRenderer,
        cursor: Option<CursorArgs>,
        output: (u32, u32),
        rendered: bool,
        gate: &mut SplashGate,
    ) -> Result<bool, String> {
        self.present_impl(renderer, cursor, output, None, rendered, gate)
    }

    pub fn present_in(
        &mut self,
        renderer: &WgpuRenderer,
        cursor: Option<CursorArgs>,
        output: (u32, u32),
        viewport: Viewport,
        rendered: bool,
        gate: &mut SplashGate,
    ) -> Result<bool, String> {
        self.present_impl(renderer, cursor, output, Some(viewport), rendered, gate)
    }

    fn present_impl(
        &mut self,
        renderer: &WgpuRenderer,
        cursor: Option<CursorArgs>,
        output: (u32, u32),
        scene: Option<Viewport>,
        rendered: bool,
        gate: &mut SplashGate,
    ) -> Result<bool, String> {
        let Some(screen @ (_, width, height, texture)) = renderer.screen_target() else {
            return Ok(false);
        };
        if gate.holding() {
            if rendered && !self.visible && self.splash_checks < 4 {
                self.splash_checks += 1;
                let surface = yu_render::wgpu::readback::read_texture(&self.ctx, texture, width, height)
                    .map_err(|e| format!("Switch first frame: {e}"))?;
                self.visible = surface_has_visible_content(&surface);
            }
            if gate.observe_visible(self.visible) {
                return Ok(false);
            }
            self.dirty = true;
        }
        let viewport = scene.unwrap_or_else(|| Viewport::new(output.0, output.1, width, height));
        self.window.resize(&self.ctx.device, output.0, output.1);
        self.dirty |= rendered || cursor != self.previous || Some(viewport) != self.previous_viewport;
        let overlay = cursor.map(|c| {
            let pointer = match c.kind {
                CursorKind::Arrow => &self.arrow,
                CursorKind::Hand => &self.hand,
            };
            PresentOverlay {
                pipeline: &self.pointer_pipeline,
                bind_group: &pointer.group,
                viewport: Some(overlay_viewport_in(
                    pointer.geometry,
                    output,
                    viewport,
                    (width, height),
                    (c.x, c.y),
                )),
            }
        });
        let written =
            self.window
                .present_with_overlay_in(&self.ctx, Some(screen), self.dirty, overlay, viewport.to_rect())?;
        if written {
            self.previous = cursor;
            self.previous_viewport = Some(viewport);
            self.dirty = false;
        }
        Ok(written)
    }
}
