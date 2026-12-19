use core::ffi::c_char;

#[link(name = "nx")]
unsafe extern "C" {
    fn romfsMountSelf(name: *const c_char) -> u32;
    fn romfsUnmount(name: *const c_char) -> u32;
}

pub struct RomFs;

impl RomFs {
    pub fn mount() -> Option<Self> {
        // SAFETY: c"romfs" is a static NUL-terminated C string and libnx romfsMountSelf is called once per RomFs mount.
        let result = unsafe { romfsMountSelf(c"romfs".as_ptr()) };
        (result == 0).then_some(Self)
    }
}

impl Drop for RomFs {
    fn drop(&mut self) {
        // SAFETY: Drop only runs on a RomFs instance returned from a successful mount, unmounting its registered name.
        unsafe { romfsUnmount(c"romfs".as_ptr()) };
    }
}
