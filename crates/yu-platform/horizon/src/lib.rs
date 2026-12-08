#![cfg_attr(not(target_os = "horizon"), allow(unused))]

#[cfg(target_os = "horizon")]
mod horizon {
    use core::ffi::c_void;

    #[link(name = "nx")]
    unsafe extern "C" {
        fn randomGet(buf: *mut c_void, len: usize);
    }

    fn random_fill(buf: &mut [u8]) -> Result<(), getrandom::Error> {
        unsafe { randomGet(buf.as_mut_ptr().cast(), buf.len()) };
        Ok(())
    }
    getrandom::register_custom_getrandom!(random_fill);

    #[no_mangle]
    unsafe extern "Rust" fn __getrandom_v03_custom(
        dest: *mut u8,
        len: usize,
    ) -> Result<(), getrandom03::Error> {
        unsafe { randomGet(dest.cast(), len) };
        Ok(())
    }
}

#[cfg(target_os = "horizon")]
pub fn commit_save_device() -> Result<(), i32> {
    unsafe extern "C" {
        fn yu_save_commit() -> i32;
    }
    let result = unsafe { yu_save_commit() };
    if result == 0 {
        Ok(())
    } else {
        Err(result)
    }
}

#[cfg(not(target_os = "horizon"))]
pub fn commit_save_device() -> Result<(), i32> {
    Ok(())
}
