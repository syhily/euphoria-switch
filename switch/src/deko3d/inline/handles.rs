use crate::deko3d::ffi::DkResHandle;

/// # Safety
/// Must follow the deko3d C inline API contract.
pub unsafe fn dkMakeImageHandle(id: u32) -> DkResHandle {
    id & ((1u32 << 20) - 1)
}

/// # Safety
/// Must follow the deko3d C inline API contract.
pub unsafe fn dkMakeSamplerHandle(id: u32) -> DkResHandle {
    id << 20
}

/// # Safety
/// Must follow the deko3d C inline API contract.
pub unsafe fn dkMakeTextureHandle(imageId: u32, samplerId: u32) -> DkResHandle {
    dkMakeImageHandle(imageId) | dkMakeSamplerHandle(samplerId)
}
