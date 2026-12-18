use crate::ffi::DkResHandle;

pub unsafe fn dkMakeImageHandle(id: u32) -> DkResHandle {
    id & ((1u32 << 20) - 1)
}

pub unsafe fn dkMakeSamplerHandle(id: u32) -> DkResHandle {
    id << 20
}

pub unsafe fn dkMakeTextureHandle(imageId: u32, samplerId: u32) -> DkResHandle {
    dkMakeImageHandle(imageId) | dkMakeSamplerHandle(samplerId)
}
