use core::ffi::c_char;

#[link(name = "nx")]
unsafe extern "C" {
    fn romfsMountSelf(name: *const c_char) -> u32;
    fn romfsUnmount(name: *const c_char) -> u32;
}

pub struct RomFs;

impl RomFs {
    pub fn mount() -> Option<Self> {
        let result = unsafe { romfsMountSelf(c"romfs".as_ptr()) };
        (result == 0).then_some(Self)
    }
}

impl Drop for RomFs {
    fn drop(&mut self) {
        unsafe { romfsUnmount(c"romfs".as_ptr()) };
    }
}
