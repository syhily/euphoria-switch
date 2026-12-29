use std::sync::Arc;

use raw_window_handle::HasDisplayHandle;
use raw_window_handle::HasWindowHandle;
use winit::application::ApplicationHandler;
use winit::event::StartCause;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::event_loop::EventLoop;
use winit::platform::pump_events::EventLoopExtPumpEvents;
use winit::window::CustomCursor;
use winit::window::Window;
use winit::window::WindowAttributes;
use winit::window::WindowId;
use yu_engine::engine::Engine;
use yu_render::wgpu::GpuContext;
use yu_render::wgpu::presenter::WindowPresenter;

pub fn create_window_on_loop(event_loop: &mut EventLoop<()>, attrs: WindowAttributes) -> Result<Arc<Window>, String> {
    struct Creator {
        attrs: Option<WindowAttributes>,
        result: Option<Result<Arc<Window>, String>>,
    }

    impl ApplicationHandler for Creator {
        fn new_events(&mut self, active: &ActiveEventLoop, _cause: StartCause) {
            if let Some(attrs) = self.attrs.take() {
                self.result = Some(
                    active
                        .create_window(attrs)
                        .map(Arc::new)
                        .map_err(|e| format!("create window failed: {e}")),
                );
            }
        }

        fn resumed(&mut self, _active: &ActiveEventLoop) {}

        fn window_event(&mut self, _active: &ActiveEventLoop, _id: WindowId, _event: WindowEvent) {}
    }

    let mut creator = Creator {
        attrs: Some(attrs),
        result: None,
    };
    let _ = event_loop.pump_app_events(Some(std::time::Duration::ZERO), &mut creator);
    creator
        .result
        .unwrap_or_else(|| Err("window creation was not dispatched".to_string()))
}

pub fn create_custom_cursor_on_loop(
    event_loop: &mut EventLoop<()>,
    rgba: Vec<u8>,
    width: u16,
    height: u16,
    hotspot_x: u16,
    hotspot_y: u16,
) -> Option<CustomCursor> {
    struct CursorCreator {
        source: Option<winit::window::CustomCursorSource>,
        cursor: Option<CustomCursor>,
    }

    impl ApplicationHandler for CursorCreator {
        fn new_events(&mut self, active: &ActiveEventLoop, _cause: StartCause) {
            if let Some(source) = self.source.take() {
                self.cursor = Some(active.create_custom_cursor(source));
            }
        }

        fn resumed(&mut self, _active: &ActiveEventLoop) {}

        fn window_event(&mut self, _active: &ActiveEventLoop, _id: WindowId, _event: WindowEvent) {}
    }

    let source = winit::window::CustomCursor::from_rgba(rgba, width, height, hotspot_x, hotspot_y).ok()?;
    let mut creator = CursorCreator {
        source: Some(source),
        cursor: None,
    };
    let _ = event_loop.pump_app_events(Some(std::time::Duration::ZERO), &mut creator);
    creator.cursor
}

pub fn create_surface_presenter(
    ctx: &GpuContext,
    window: &Window,
    size: (u32, u32),
    label: &'static str,
) -> Result<WindowPresenter, String> {
    let display = window
        .display_handle()
        .map_err(|error| format!("display handle: {error}"))?
        .as_raw();
    let raw_window = window
        .window_handle()
        .map_err(|error| format!("window handle: {error}"))?
        .as_raw();
    let target = wgpu::SurfaceTargetUnsafe::RawHandle {
        raw_display_handle: Some(display),
        raw_window_handle: raw_window,
    };
    // SAFETY: caller keeps the winit window alive and drops the presenter before the window.
    let surface = unsafe { ctx.instance.create_surface_unsafe(target) }
        .map_err(|error| format!("create surface failed: {error}"))?;
    WindowPresenter::new(ctx, surface, size, label, 2)
}

pub struct LinuxPresenter(pub WindowPresenter);

impl LinuxPresenter {
    pub fn new(ctx: &GpuContext, window: &Window, size: (u32, u32)) -> Result<Self, String> {
        create_surface_presenter(ctx, window, size, "linux present").map(Self)
    }

    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.0.resize(device, width, height);
        }
    }

    pub fn reset_bindings(&mut self) {
        self.0.reset_bindings();
    }

    pub fn present(&mut self, ctx: &GpuContext, engine: &Engine) -> Result<bool, String> {
        let screen = engine.wgpu_renderer().and_then(|renderer| renderer.screen_target());
        self.0.present(ctx, screen)
    }
}
