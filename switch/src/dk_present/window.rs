use core::ffi::c_void;
use core::ptr::NonNull;

use raw_window_handle::AndroidDisplayHandle;
use raw_window_handle::AndroidNdkWindowHandle;
use raw_window_handle::RawDisplayHandle;
use raw_window_handle::RawWindowHandle;

unsafe extern "C" {
    fn nwindowGetDefault() -> *mut c_void;
    fn nwindowGetDimensions(window: *mut c_void, width: *mut u32, height: *mut u32) -> i32;
}

fn window() -> Option<NonNull<c_void>> {
    // SAFETY: libnx returns the process-owned default NWindow or null.
    NonNull::new(unsafe { nwindowGetDefault() })
}

pub fn window_size() -> (u32, u32) {
    let (mut w, mut h) = (0, 0);
    if let Some(win) = window()
        // SAFETY: The libnx window lives through process shutdown and the outputs are writable u32 values.
        && unsafe { nwindowGetDimensions(win.as_ptr(), &mut w, &mut h) } == 0 && w > 0 && h > 0
    {
        (w, h)
    } else {
        (1280, 720)
    }
}

pub(crate) fn create_surface(instance: &wgpu::Instance) -> Result<wgpu::Surface<'static>, String> {
    let win = window().ok_or("libnx default window unavailable")?;
    let target = wgpu::SurfaceTargetUnsafe::RawHandle {
        raw_display_handle: Some(RawDisplayHandle::Android(AndroidDisplayHandle::new())),
        raw_window_handle: RawWindowHandle::AndroidNdk(AndroidNdkWindowHandle::new(win)),
    };
    // SAFETY: Only the deko3d HAL interprets this handle, as a process-lifetime libnx NWindow.
    unsafe { instance.create_surface_unsafe(target) }.map_err(|e| format!("Switch GPU surface: {e}"))
}
