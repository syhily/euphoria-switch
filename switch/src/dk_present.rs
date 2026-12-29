pub mod dksh;
#[cfg(all(target_os = "horizon", any(not(feature = "gpu"), feature = "gpu-probe")))]
pub mod ffi;
pub mod geometry;
#[cfg(all(target_os = "horizon", any(not(feature = "gpu"), feature = "gpu-probe")))]
mod gpu;
#[cfg(any(feature = "gpu", feature = "gpu-probe"))]
pub mod vectors;
#[cfg(all(target_os = "horizon", feature = "gpu", not(feature = "gpu-probe")))]
mod window;

#[cfg(all(target_os = "horizon", any(not(feature = "gpu"), feature = "gpu-probe")))]
pub use gpu::DkPresenter;
#[cfg(all(target_os = "horizon", any(not(feature = "gpu"), feature = "gpu-probe")))]
pub use gpu::window_size;
#[cfg(all(target_os = "horizon", feature = "gpu", not(feature = "gpu-probe")))]
pub(crate) use window::create_surface;
#[cfg(all(target_os = "horizon", feature = "gpu", not(feature = "gpu-probe")))]
pub use window::window_size;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorKind {
    Arrow,
    Hand,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorArgs {
    pub kind: CursorKind,
    pub x: i64,
    pub y: i64,
}
