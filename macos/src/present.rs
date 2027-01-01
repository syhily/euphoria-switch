use yu_engine::engine::Engine;
use yu_render::wgpu::GpuContext;
use yu_render::wgpu::presenter::WindowPresenter;

pub struct MetalPresenter(pub WindowPresenter);

impl MetalPresenter {
    pub fn new(ctx: &GpuContext, view_ptr: *mut std::ffi::c_void, initial_size: (u32, u32)) -> Result<Self, String> {
        use raw_window_handle::AppKitDisplayHandle;
        use raw_window_handle::AppKitWindowHandle;
        use raw_window_handle::RawDisplayHandle;
        use raw_window_handle::RawWindowHandle;

        let ns_view = std::ptr::NonNull::new(view_ptr).ok_or_else(|| "contentView is null".to_string())?;
        let target = wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(RawDisplayHandle::AppKit(AppKitDisplayHandle::new())),
            raw_window_handle: RawWindowHandle::AppKit(AppKitWindowHandle::new(ns_view)),
        };
        // SAFETY: caller keeps the NSView alive for the lifetime of the returned presenter.
        let surface = unsafe { ctx.instance.create_surface_unsafe(target) }
            .map_err(|error| format!("create Metal surface failed: {error}"))?;
        WindowPresenter::new(ctx, surface, initial_size, "macOS present", 2).map(Self)
    }

    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        self.0.resize(device, width, height);
    }

    pub fn reset_bindings(&mut self) {
        self.0.reset_bindings();
    }

    pub fn swapchain_bytes(&self) -> u64 {
        self.0.swapchain_bytes()
    }

    pub fn present(&mut self, ctx: &GpuContext, engine: &Engine) -> Result<bool, String> {
        let screen = engine.wgpu_renderer().and_then(|renderer| renderer.screen_target());
        self.0.present(ctx, screen)
    }
}
