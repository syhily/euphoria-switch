pub mod app;
pub mod audio;
pub mod crash;
pub mod cursor;
pub mod dx12_init;
pub mod gdi_present;
pub mod input;
pub mod input_dialog;
pub mod overlay;
pub mod paths;
pub mod present;
pub mod seh_guard;
pub mod tray;
pub mod window;
pub mod window_proc;

#[cfg(all(windows, target_arch = "aarch64"))]
unsafe extern "C" {
    fn sin(x: f64) -> f64;
    fn cos(x: f64) -> f64;
    fn sinf(x: f32) -> f32;
    fn cosf(x: f32) -> f32;
}

#[cfg(all(windows, target_arch = "aarch64"))]
#[unsafe(export_name = "sincos")]
#[inline(never)]
unsafe extern "C" fn sincos_symbol(x: f64, s: *mut f64, c: *mut f64) {
    // SAFETY: sin and cos are UCRT C math functions accepting any f64 input.
    let (sin_v, cos_v) = unsafe { (sin(x), cos(x)) };
    // SAFETY: caller provides two writable f64 outputs per the C sincos ABI.
    unsafe {
        *s = sin_v;
        *c = cos_v;
    }
}

#[cfg(all(windows, target_arch = "aarch64"))]
#[unsafe(export_name = "sincosf")]
#[inline(never)]
unsafe extern "C" fn sincosf_symbol(x: f32, s: *mut f32, c: *mut f32) {
    // SAFETY: sinf and cosf are UCRT C math functions accepting any f32 input.
    let (sin_v, cos_v) = unsafe { (sinf(x), cosf(x)) };
    // SAFETY: caller provides two writable f32 outputs per the C sincosf ABI.
    unsafe {
        *s = sin_v;
        *c = cos_v;
    }
}
