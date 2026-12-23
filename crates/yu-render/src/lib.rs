pub mod core;

#[cfg(all(feature = "backend-wgpu", target_os = "windows"))]
pub(crate) mod dxil_precompiled;

#[cfg(all(feature = "backend-wgpu", target_os = "macos"))]
pub(crate) mod metal_precompiled;

#[cfg(feature = "backend-soft")]
pub mod soft;

#[cfg(feature = "backend-wgpu")]
pub mod wgpu;
