use core::ffi::c_void;

use crate::ffi::DkBlendState;
use crate::ffi::DkBufExtents;
use crate::ffi::DkCmdBuf;
use crate::ffi::DkGpuAddr;
use crate::ffi::DkImage;
use crate::ffi::DkImageLayout;
use crate::ffi::DkImageView;
use crate::ffi::DkResHandle;
use crate::ffi::DkStage;
use crate::ffi::dkCmdBufBindBlendStates;
use crate::ffi::dkCmdBufBindImages;
use crate::ffi::dkCmdBufBindRenderTargets;
use crate::ffi::dkCmdBufBindStorageBuffers;
use crate::ffi::dkCmdBufBindTextures;
use crate::ffi::dkCmdBufBindUniformBuffers;
use crate::ffi::dkCmdBufBindVtxBuffers;
use crate::ffi::dkCmdBufClearColor;

/// # Safety
/// `obj` must be a live handle returned by deko3d.
pub unsafe fn dkCmdBufBindUniformBuffer(obj: DkCmdBuf, stage: DkStage, id: u32, bufAddr: DkGpuAddr, bufSize: u32) {
    let extents = DkBufExtents {
        addr: bufAddr,
        size: bufSize,
    };
    dkCmdBufBindUniformBuffers(obj, stage, id, &extents, 1);
}

/// # Safety
/// `obj` must be a live handle returned by deko3d.
pub unsafe fn dkCmdBufBindStorageBuffer(obj: DkCmdBuf, stage: DkStage, id: u32, bufAddr: DkGpuAddr, bufSize: u32) {
    let extents = DkBufExtents {
        addr: bufAddr,
        size: bufSize,
    };
    dkCmdBufBindStorageBuffers(obj, stage, id, &extents, 1);
}

/// # Safety
/// `obj` must be a live handle returned by deko3d.
pub unsafe fn dkCmdBufBindTexture(obj: DkCmdBuf, stage: DkStage, id: u32, handle: DkResHandle) {
    dkCmdBufBindTextures(obj, stage, id, &handle, 1);
}

/// # Safety
/// `obj` must be a live handle returned by deko3d.
pub unsafe fn dkCmdBufBindImage(obj: DkCmdBuf, stage: DkStage, id: u32, handle: DkResHandle) {
    dkCmdBufBindImages(obj, stage, id, &handle, 1);
}

/// # Safety
/// `colorTarget` must be a non-null pointer to a readable, initialized `DkImageView`.
/// `depthTarget` must be a non-null pointer to a readable, initialized `DkImageView`.
pub unsafe fn dkCmdBufBindRenderTarget(
    obj: DkCmdBuf,
    colorTarget: *const DkImageView,
    depthTarget: *const DkImageView,
) {
    dkCmdBufBindRenderTargets(obj, &colorTarget, 1, depthTarget);
}

/// # Safety
/// `state` must be a non-null pointer to a readable, initialized `DkBlendState`.
pub unsafe fn dkCmdBufBindBlendState(obj: DkCmdBuf, id: u32, state: *const DkBlendState) {
    dkCmdBufBindBlendStates(obj, id, state, 1);
}

/// # Safety
/// `obj` must be a live handle returned by deko3d.
pub unsafe fn dkCmdBufBindVtxBuffer(obj: DkCmdBuf, id: u32, bufAddr: DkGpuAddr, bufSize: u32) {
    let extents = DkBufExtents {
        addr: bufAddr,
        size: bufSize,
    };
    dkCmdBufBindVtxBuffers(obj, id, &extents, 1);
}

/// # Safety
/// `obj` must be a live handle returned by deko3d.
pub unsafe fn dkCmdBufClearColorFloat(
    obj: DkCmdBuf,
    targetId: u32,
    clearMask: u32,
    red: f32,
    green: f32,
    blue: f32,
    alpha: f32,
) {
    let data = [red, green, blue, alpha];
    dkCmdBufClearColor(obj, targetId, clearMask, data.as_ptr().cast::<c_void>());
}

/// # Safety
/// `obj` must be a live handle returned by deko3d.
pub unsafe fn dkCmdBufClearColorSint(
    obj: DkCmdBuf,
    targetId: u32,
    clearMask: u32,
    red: i32,
    green: i32,
    blue: i32,
    alpha: i32,
) {
    let data = [red, green, blue, alpha];
    dkCmdBufClearColor(obj, targetId, clearMask, data.as_ptr().cast::<c_void>());
}

/// # Safety
/// `obj` must be a live handle returned by deko3d.
pub unsafe fn dkCmdBufClearColorUint(
    obj: DkCmdBuf,
    targetId: u32,
    clearMask: u32,
    red: u32,
    green: u32,
    blue: u32,
    alpha: u32,
) {
    let data = [red, green, blue, alpha];
    dkCmdBufClearColor(obj, targetId, clearMask, data.as_ptr().cast::<c_void>());
}

/// # Safety
/// `obj` must be a non-null pointer to a readable, initialized `DkImage`.
pub unsafe fn dkImageGetLayout(obj: *const DkImage) -> *const DkImageLayout {
    obj.cast()
}
