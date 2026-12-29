pub mod dksh;
pub mod geometry;
#[cfg(feature = "gpu-probe")]
pub mod vectors;

#[cfg(target_os = "horizon")]
pub mod ffi;
#[cfg(target_os = "horizon")]
mod gpu;

#[cfg(target_os = "horizon")]
pub use gpu::CursorArgs;
#[cfg(target_os = "horizon")]
pub use gpu::CursorKind;
#[cfg(target_os = "horizon")]
pub use gpu::DkPresenter;
#[cfg(target_os = "horizon")]
pub use gpu::window_size;
