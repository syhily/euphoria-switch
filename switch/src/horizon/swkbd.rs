use core::ffi::CStr;
use std::ffi::CString;

use crate::horizon::swkbd_abi::SwkbdConfig;
use crate::horizon::swkbd_abi::SwkbdResult;

pub trait SwkbdApi {
    fn create(&mut self, config: &mut SwkbdConfig) -> SwkbdResult;
    fn close(&mut self, config: &mut SwkbdConfig);
    fn preset_default(&mut self, config: &mut SwkbdConfig);
    fn set_header(&mut self, config: &mut SwkbdConfig, text: &CStr);
    fn set_guide(&mut self, config: &mut SwkbdConfig, text: &CStr);
    fn set_initial(&mut self, config: &mut SwkbdConfig, text: &CStr);
    fn show(&mut self, config: &mut SwkbdConfig, out: &mut [u8]) -> SwkbdResult;
}

pub fn run_keyboard(
    api: &mut dyn SwkbdApi,
    header: &str,
    guide: &str,
    initial: &str,
    max_chars: u32,
) -> Result<Option<String>, String> {
    let sanitize = |s: &str| CString::new(s.replace('\0', " ")).unwrap_or_default();
    let header_c = sanitize(header);
    let guide_c = sanitize(guide);
    let initial_c = sanitize(initial);

    let mut config = SwkbdConfig::default();
    let create_rc = api.create(&mut config);
    if create_rc != 0 {
        log::warn!("swkbdCreate failed with result 0x{create_rc:08x}");
        return Err(format!("swkbdCreate failed with result 0x{create_rc:08x}"));
    }
    let result = show_opened(api, &mut config, &header_c, &guide_c, &initial_c, max_chars);
    api.close(&mut config);
    result
}

fn show_opened(
    api: &mut dyn SwkbdApi,
    config: &mut SwkbdConfig,
    header: &CStr,
    guide: &CStr,
    initial: &CStr,
    max_chars: u32,
) -> Result<Option<String>, String> {
    api.preset_default(config);
    if !header.to_bytes().is_empty() {
        api.set_header(config, header);
    }
    if !guide.to_bytes().is_empty() {
        api.set_guide(config, guide);
    }
    api.set_initial(config, initial);
    let max_chars = if max_chars == 0 { 64 } else { max_chars };
    config.arg.arg.string_len_max = max_chars;
    config.arg.arg.return_button_flag = 0;

    let mut out = [0u8; 4096];
    let rc = api.show(config, &mut out);
    if rc != 0 {
        log::info!("swkbd cancelled by user (result 0x{rc:08x})");
        return Ok(None);
    }
    let end = out.iter().position(|&b| b == 0).unwrap_or(out.len());
    let text = String::from_utf8_lossy(&out[..end]).into_owned();
    Ok(Some(text))
}

#[cfg(target_os = "horizon")]
pub struct LibnxSwkbdApi;

#[cfg(target_os = "horizon")]
mod platform {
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
}

#[cfg(target_os = "horizon")]
pub fn show_text_keyboard(header: &str, guide: &str, initial: &str, max_chars: u32) -> Option<String> {
    run_keyboard(&mut LibnxSwkbdApi, header, guide, initial, max_chars).unwrap_or_else(|error| {
        log::warn!("{error}");
        None
    })
}
