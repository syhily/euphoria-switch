use core::ffi::CStr;
use core::ffi::c_char;

use crate::horizon::swkbd::LibnxSwkbdApi;
use crate::horizon::swkbd::SwkbdApi;
use crate::horizon::swkbd_abi::SwkbdConfig;
use crate::horizon::swkbd_abi::SwkbdResult;

unsafe extern "C" {
    fn swkbdCreate(config: *mut SwkbdConfig, max_dictwords: i32) -> SwkbdResult;
    fn swkbdClose(config: *mut SwkbdConfig);
    fn swkbdConfigMakePresetDefault(config: *mut SwkbdConfig);
    fn swkbdConfigSetHeaderText(config: *mut SwkbdConfig, text: *const c_char);
    fn swkbdConfigSetGuideText(config: *mut SwkbdConfig, text: *const c_char);
    fn swkbdConfigSetInitialText(config: *mut SwkbdConfig, text: *const c_char);
    fn swkbdShow(config: *mut SwkbdConfig, out_string: *mut c_char, out_size: usize) -> SwkbdResult;
}

impl SwkbdApi for LibnxSwkbdApi {
    fn create(&mut self, config: &mut SwkbdConfig) -> SwkbdResult {
        // SAFETY: config is a valid mutable SwkbdConfig matching libnx swkbd.h layout.
        unsafe { swkbdCreate(config, 0) }
    }

    fn close(&mut self, config: &mut SwkbdConfig) {
        // SAFETY: config was successfully initialized by swkbdCreate and is closed exactly once here.
        unsafe { swkbdClose(config) };
    }

    fn preset_default(&mut self, config: &mut SwkbdConfig) {
        // SAFETY: config is initialized by swkbdCreate.
        unsafe { swkbdConfigMakePresetDefault(config) };
    }

    fn set_header(&mut self, config: &mut SwkbdConfig, text: &CStr) {
        // SAFETY: config is initialized and text is a valid NUL-terminated C string for the duration of the call.
        unsafe { swkbdConfigSetHeaderText(config, text.as_ptr()) };
    }

    fn set_guide(&mut self, config: &mut SwkbdConfig, text: &CStr) {
        // SAFETY: config is initialized and text is a valid NUL-terminated C string for the duration of the call.
        unsafe { swkbdConfigSetGuideText(config, text.as_ptr()) };
    }

    fn set_initial(&mut self, config: &mut SwkbdConfig, text: &CStr) {
        // SAFETY: config is initialized and text is a valid NUL-terminated C string for the duration of the call.
        unsafe { swkbdConfigSetInitialText(config, text.as_ptr()) };
    }

    fn show(&mut self, config: &mut SwkbdConfig, out: &mut [u8]) -> SwkbdResult {
        // SAFETY: config is initialized and out is a non-empty writable byte slice.
        unsafe { swkbdShow(config, out.as_mut_ptr().cast(), out.len()) }
    }
}
