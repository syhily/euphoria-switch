use std::path::Path;
use std::time::Duration;
use std::time::Instant;

use yu_engine::engine::Engine;
use yu_render::wgpu::GpuContext;

use crate::present::DxPresenter;

pub(crate) enum HostPresenter {
    Wgpu {
        ctx: Box<GpuContext>,
        presenter: Box<DxPresenter>,
    },
    D3d12CpuFrame {
        ctx: Box<GpuContext>,
        presenter: Box<DxPresenter>,
    },
    Soft(crate::gdi_present::GdiPresenter),
}

impl HostPresenter {
    pub(crate) fn resize(&mut self, w: u32, h: u32) {
        match self {
            Self::Wgpu { ctx, presenter } | Self::D3d12CpuFrame { ctx, presenter } => {
                presenter.resize(&ctx.device, w, h);
            }
            Self::Soft(_) => {}
        }
    }

    pub(crate) fn reset_bindings(&mut self) {
        match self {
            Self::Wgpu { presenter, .. } | Self::D3d12CpuFrame { presenter, .. } => {
                presenter.reset_bindings();
            }
            Self::Soft(_) => {}
        }
    }

    pub(crate) fn present(
        &mut self,
        engine: &Engine,
        last_surface: Option<&std::sync::Arc<yu_render::core::Surface>>,
        content_changed: bool,
        hwnd: *mut std::ffi::c_void,
    ) -> Result<(), String> {
        match self {
            Self::Wgpu { ctx, presenter } => {
                presenter.present_if_needed(ctx.as_ref(), engine, content_changed)?;
                Ok(())
            }
            Self::D3d12CpuFrame { ctx, presenter } => {
                if let Some(surface) = last_surface {
                    presenter.present_surface(ctx.as_ref(), surface)?;
                }
                Ok(())
            }
            Self::Soft(presenter) => {
                if let Some(surface) = last_surface {
                    presenter.present(hwnd, &surface.rgba, surface.width, surface.height);
                }
                Ok(())
            }
        }
    }

    pub(crate) fn save_screenshot(
        &self,
        engine: &Engine,
        last_surface: Option<&std::sync::Arc<yu_render::core::Surface>>,
        path: &Path,
    ) -> Result<(), String> {
        match self {
            Self::Wgpu { ctx, .. } => save_screen_target(ctx.as_ref(), engine, path),
            Self::D3d12CpuFrame { .. } | Self::Soft(_) => {
                let surface = last_surface.ok_or_else(|| "no rendered frame surface available".to_string())?;
                yu_render::core::png::write_png(path, surface)
                    .map_err(|e| format!("write screenshot {}: {e}", path.display()))
            }
        }
    }
}

pub(crate) fn save_screen_target(ctx: &GpuContext, engine: &Engine, path: &Path) -> Result<(), String> {
    let (_id, width, height, texture) = engine
        .wgpu_renderer()
        .and_then(|r| r.screen_target())
        .ok_or_else(|| "engine has no GPU screen target".to_string())?;
    let rgba = yu_render::wgpu::readback::dump_texture(ctx, texture, width, height)
        .map_err(|e| format!("read GPU screen target: {e}"))?;
    let surface = yu_render::core::Surface { width, height, rgba };
    yu_render::core::png::write_png(path, &surface).map_err(|e| format!("write screenshot {}: {e}", path.display()))?;
    Ok(())
}

pub(crate) struct TimerResolutionGuard;

impl TimerResolutionGuard {
    pub(crate) fn acquire() -> Self {
        #[cfg(windows)]
        // SAFETY: timeBeginPeriod adjusts process timer resolution without touching pointers and pairs with
        // timeEndPeriod in Drop.
        unsafe {
            windows_sys::Win32::Media::timeBeginPeriod(1);
        }
        Self
    }
}

impl Drop for TimerResolutionGuard {
    fn drop(&mut self) {
        #[cfg(windows)]
        // SAFETY: timeEndPeriod balances the timeBeginPeriod(1) call made in TimerResolutionGuard::acquire.
        unsafe {
            windows_sys::Win32::Media::timeEndPeriod(1);
        }
    }
}

pub(crate) fn sleep_until_next_tick(target: Instant, interval: Duration) -> Instant {
    let now = Instant::now();
    if now >= target {
        let behind = now.saturating_duration_since(target);
        if behind > interval {
            return now + interval;
        }
        return target + interval;
    }
    loop {
        let remaining = target.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        if remaining > Duration::from_millis(2) {
            std::thread::sleep(remaining - Duration::from_millis(2));
        } else {
            std::hint::spin_loop();
            if remaining > Duration::from_micros(200) {
                std::thread::yield_now();
            }
        }
    }
    let after = Instant::now();
    if after > target + interval {
        after + interval
    } else {
        target + interval
    }
}
