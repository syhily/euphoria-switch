use core::ffi::c_int;

use libc::c_long;

// newlib queries page size through sysconf(_SC_PAGESIZE); Rust std's available_parallelism() returns
// Unsupported on target_os = "horizon" and never calls sysconf for processor counts.
const SC_PAGESIZE: c_int = 8;
const PAGE_SIZE: c_long = 0x1000;

#[unsafe(no_mangle)]
extern "C" fn sysconf(name: c_int) -> c_long {
    if name == SC_PAGESIZE {
        return PAGE_SIZE;
    }
    -1
}
