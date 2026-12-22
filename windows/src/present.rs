use raw_window_handle::RawDisplayHandle;
use raw_window_handle::RawWindowHandle;
use yu_engine::engine::Engine;
use yu_render::wgpu::GpuContext;
use yu_render::wgpu::presenter::WindowPresenter;

pub struct DxPresenter(pub WindowPresenter);

impl DxPresenter {
    pub fn new(
        ctx: &GpuContext,
        raw_display: RawDisplayHandle,
        raw_window: RawWindowHandle,
        size: (u32, u32),
    ) -> Result<Self, String> {
        let target = wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(raw_display),
            raw_window_handle: raw_window,
        };
        // SAFETY: caller keeps the window handle valid for the lifetime of the returned presenter.
        let surface = unsafe { ctx.instance.create_surface_unsafe(target) }
            .map_err(|error| format!("create wgpu surface failed: {error}"))?;
        WindowPresenter::new(ctx, surface, size, "windows present", 2).map(Self)
    }

    pub fn request_present(&mut self) {
        self.0.reset_bindings();
    }

    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        self.0.resize(device, width, height);
    }

    pub fn reset_bindings(&mut self) {
        self.0.reset_bindings();
    }

    pub fn present(&mut self, ctx: &GpuContext, engine: &Engine) -> Result<bool, String> {
        self.present_if_needed(ctx, engine, true)
    }

    pub fn present_if_needed(
        &mut self,
        ctx: &GpuContext,
        engine: &Engine,
        content_changed: bool,
    ) -> Result<bool, String> {
        let screen = engine.wgpu_renderer().and_then(|r| r.screen_target());
        self.0.present_if_needed(ctx, screen, content_changed)
    }
}

impl DxPresenter {
    pub fn present_surface(&mut self, ctx: &GpuContext, surface: &yu_render::core::Surface) -> Result<bool, String> {
        self.0
            .present_cpu_rgba(ctx, &surface.rgba, surface.width, surface.height)
    }
}
