pub mod core;

#[cfg(feature = "backend-wgpu")]
pub mod dxil_precompiled;

#[cfg(feature = "backend-wgpu")]
pub mod metal_precompiled;

#[cfg(feature = "backend-soft")]
pub mod soft;

#[cfg(feature = "backend-wgpu")]
pub mod wgpu;
