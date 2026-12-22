#![allow(
    clippy::enum_variant_names,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals
)]

use core::ffi::c_char;
use core::ffi::c_void;

use crate::deko3d::ffi::enums::DkResult;
use crate::deko3d::ffi::enums::DkTileSize;
use crate::deko3d::ffi::handles::DkCmdBufHandle;
use crate::deko3d::ffi::handles::DkDeviceHandle;
use crate::deko3d::ffi::handles::DkMemBlockHandle;
use crate::deko3d::ffi::handles::DkQueueHandle;
use crate::deko3d::ffi::handles::DkSwapchainHandle;

pub type DkGpuAddr = u64;

pub type DkCmdList = usize;

pub type DkDevice = *mut DkDeviceHandle;

pub type DkMemBlock = *mut DkMemBlockHandle;

pub type DkCmdBuf = *mut DkCmdBufHandle;

pub type DkQueue = *mut DkQueueHandle;

pub type DkSwapchain = *mut DkSwapchainHandle;

pub type DkDebugFunc =
    Option<unsafe extern "C" fn(user: *mut c_void, context: *const c_char, result: DkResult, message: *const c_char)>;

pub type DkAllocFunc =
    Option<unsafe extern "C" fn(user: *mut c_void, alignment: usize, size: usize, out: *mut *mut c_void) -> DkResult>;

pub type DkFreeFunc = Option<unsafe extern "C" fn(user: *mut c_void, mem: *mut c_void)>;

pub type DkCmdBufAddMemFunc = Option<unsafe extern "C" fn(user: *mut c_void, cmdbuf: DkCmdBuf, min_req_size: usize)>;

#[repr(C)]
#[derive(Copy, Clone)]
pub union DkImageLayoutStride {
    pub pitchStride: u32,
    pub tileSize: DkTileSize,
}

impl core::fmt::Debug for DkImageLayoutStride {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("DkImageLayoutStride")
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub union DkBorderColor {
    pub value_f: f32,
    pub value_ui: u32,
    pub value_i: i32,
}

impl core::fmt::Debug for DkBorderColor {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("DkBorderColor")
    }
}
