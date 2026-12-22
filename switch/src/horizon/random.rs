use core::ffi::c_void;

#[link(name = "nx")]
unsafe extern "C" {
    fn randomGet(buf: *mut c_void, len: usize);
}

fn random_fill(buf: &mut [u8]) -> Result<(), getrandom::Error> {
    // SAFETY: libnx randomGet writes exactly len bytes into the provided mutable slice pointer.
    unsafe { randomGet(buf.as_mut_ptr().cast(), buf.len()) };
    Ok(())
}
getrandom::register_custom_getrandom!(random_fill);

#[unsafe(no_mangle)]
unsafe extern "Rust" fn __getrandom_v03_custom(dest: *mut u8, len: usize) -> Result<(), getrandom03::Error> {
    // SAFETY: getrandom v0.3 contract guarantees dest is valid for len writable bytes.
    unsafe { randomGet(dest.cast(), len) };
    Ok(())
}

#[unsafe(no_mangle)]
extern "C" fn getrandom(buf: *mut c_void, len: usize, _flags: u32) -> libc::c_int {
    // SAFETY: POSIX getrandom caller supplies a writable buffer of at least len bytes.
    unsafe { randomGet(buf, len) };
    len as libc::c_int
}
