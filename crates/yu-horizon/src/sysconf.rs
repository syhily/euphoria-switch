use core::ffi::c_int;

use libc::c_long;

const PAGE_SIZE_QUERY: c_int = 8;
const PROCESSOR_COUNT_QUERIES: [c_int; 2] = [9, 10];
const PAGE_SIZE: c_long = 0x1000;
const CURRENT_PROCESS: u32 = 0xffff8001;
const INFO_TYPE_CORE_MASK: u32 = 0;

#[link(name = "nx")]
unsafe extern "C" {
    fn svcGetInfo(out: *mut u64, id0: u32, handle: u32, id1: u64) -> u32;
}

#[unsafe(no_mangle)]
extern "C" fn sysconf(name: c_int) -> c_long {
    if name == PAGE_SIZE_QUERY {
        return PAGE_SIZE;
    }
    if PROCESSOR_COUNT_QUERIES.contains(&name) {
        let mut mask = 0u64;
        return if unsafe {
            // SAFETY: mask is valid u64 stack storage and svcGetInfo id0=InfoType_CoreMask is a read-only Horizon SVC.
            svcGetInfo(&mut mask, INFO_TYPE_CORE_MASK, CURRENT_PROCESS, 0)
        } != 0
        {
            1
        } else {
            c_long::from(mask.count_ones())
        };
    }
    -1
}
