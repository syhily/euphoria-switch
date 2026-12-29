use core::ffi::c_void;
use core::sync::atomic::AtomicUsize;
use core::sync::atomic::Ordering;

use crate::deko3d::ffi::DkDeviceMaker;
use crate::deko3d::ffi::DkResult;

const HEADER_WORDS: usize = 2;
const HEADER_BYTES: usize = HEADER_WORDS * core::mem::size_of::<usize>();
const WARN_STEP_BYTES: usize = 128 * 1024 * 1024;
const FIRST_WARN_BYTES: usize = 512 * 1024 * 1024;

static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
static PEAK_BYTES: AtomicUsize = AtomicUsize::new(0);
static LIVE_ALLOCS: AtomicUsize = AtomicUsize::new(0);
static TOTAL_ALLOCS: AtomicUsize = AtomicUsize::new(0);
static FAILURES: AtomicUsize = AtomicUsize::new(0);
static NEXT_WARN_BYTES: AtomicUsize = AtomicUsize::new(FIRST_WARN_BYTES);

unsafe extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn free(ptr: *mut c_void);
}

pub(crate) fn configure(maker: &mut DkDeviceMaker) {
    maker.cbAlloc = Some(cb_alloc);
    maker.cbFree = Some(cb_free);
}

struct StackText {
    bytes: [u8; 512],
    len: usize,
}

impl StackText {
    fn new() -> Self {
        Self {
            bytes: [0; 512],
            len: 0,
        }
    }

    fn push_str(&mut self, text: &str) {
        for &b in text.as_bytes() {
            if self.len < self.bytes.len() {
                self.bytes[self.len] = b;
                self.len += 1;
            }
        }
    }

    fn push_num(&mut self, mut value: usize) {
        let mut digits = [0u8; 20];
        let mut n = 0;
        loop {
            digits[n] = b'0' + (value % 10) as u8;
            n += 1;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        while n > 0 {
            n -= 1;
            if self.len < self.bytes.len() {
                self.bytes[self.len] = digits[n];
                self.len += 1;
            }
        }
    }

    fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

fn report_failure(requested: usize, align: usize, live: usize, blocks: usize) {
    let mut text = StackText::new();
    text.push_str("deko3d cbAlloc failed: requested=");
    text.push_num(requested);
    text.push_str(" align=");
    text.push_num(align);
    text.push_str(" live_bytes=");
    text.push_num(live);
    text.push_str(" peak_bytes=");
    text.push_num(PEAK_BYTES.load(Ordering::Relaxed));
    text.push_str(" live_allocs=");
    text.push_num(blocks);
    text.push_str(" total_allocs=");
    text.push_num(TOTAL_ALLOCS.load(Ordering::Relaxed));
    text.push_str(" failures=");
    text.push_num(FAILURES.load(Ordering::Relaxed));
    let bytes = text.as_bytes();
    if let Ok(s) = core::str::from_utf8(bytes) {
        log::error!("{s}");
    }
    #[cfg(target_os = "horizon")]
    write_oom_file(bytes);
}

#[cfg(target_os = "horizon")]
fn write_oom_file(bytes: &[u8]) {
    unsafe extern "C" {
        fn open(path: *const core::ffi::c_char, flags: core::ffi::c_int, ...) -> core::ffi::c_int;
        fn write(fd: core::ffi::c_int, buf: *const c_void, len: usize) -> isize;
        fn close(fd: core::ffi::c_int) -> core::ffi::c_int;
    }
    const O_WRONLY_CREAT_APPEND: core::ffi::c_int = libc::O_WRONLY | libc::O_CREAT | libc::O_APPEND;
    const NEWLINE: &[u8] = b"\n";
    unsafe {
        // SAFETY: fixed NUL-terminated path; fd is checked before write; buf and NEWLINE outlive the calls.
        let fd = open(
            c"sdmc:/switch/euphoria/deko3d-oom.log".as_ptr(),
            O_WRONLY_CREAT_APPEND,
            0o666u32,
        );
        if fd >= 0 {
            write(fd, bytes.as_ptr().cast(), bytes.len());
            write(fd, NEWLINE.as_ptr().cast(), NEWLINE.len());
            close(fd);
        }
    }
}

unsafe extern "C" fn cb_alloc(_user: *mut c_void, alignment: usize, size: usize, out: *mut *mut c_void) -> DkResult {
    if out.is_null() {
        return DkResult::DkResult_OutOfMemory;
    }
    // SAFETY: out was checked non-null; writing a null sentinel is valid on failure return.
    unsafe { *out = core::ptr::null_mut() };
    let Some(align) = alignment.max(16).checked_next_power_of_two() else {
        return DkResult::DkResult_OutOfMemory;
    };
    let Some(raw_size) = HEADER_BYTES
        .checked_add(align - 1)
        .and_then(|overhead| size.checked_add(overhead))
    else {
        FAILURES.fetch_add(1, Ordering::Relaxed);
        report_failure(
            size,
            align,
            LIVE_BYTES.load(Ordering::Relaxed),
            LIVE_ALLOCS.load(Ordering::Relaxed),
        );
        return DkResult::DkResult_OutOfMemory;
    };
    // SAFETY: raw_size fits in usize; malloc returns a block of at least raw_size bytes.
    let raw = unsafe { malloc(raw_size) };
    if raw.is_null() {
        FAILURES.fetch_add(1, Ordering::Relaxed);
        report_failure(
            size,
            align,
            LIVE_BYTES.load(Ordering::Relaxed),
            LIVE_ALLOCS.load(Ordering::Relaxed),
        );
        return DkResult::DkResult_OutOfMemory;
    }
    let base = raw as usize;
    let start = (base + HEADER_BYTES + align - 1) & !(align - 1);
    // SAFETY: start - base >= HEADER_BYTES and is a multiple of usize size, so header = start - 2 words
    // and header + 1 lie inside the allocated raw_size buffer aligned to usize.
    unsafe {
        let header = (start as *mut usize).sub(2);
        header.write(raw as usize);
        header.add(1).write(size);
        *out = start as *mut c_void;
    }
    let live = LIVE_BYTES.fetch_add(size, Ordering::Relaxed).saturating_add(size);
    LIVE_ALLOCS.fetch_add(1, Ordering::Relaxed);
    TOTAL_ALLOCS.fetch_add(1, Ordering::Relaxed);
    PEAK_BYTES.fetch_max(live, Ordering::Relaxed);
    let next = NEXT_WARN_BYTES.load(Ordering::Relaxed);
    if live >= next {
        let advanced = next.saturating_add(WARN_STEP_BYTES);
        if NEXT_WARN_BYTES
            .compare_exchange(next, advanced, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        {
            log::warn!(
                "deko3d cbAlloc pressure: live={} MiB peak={} MiB live_allocs={} requested={} bytes",
                live / (1024 * 1024),
                PEAK_BYTES.load(Ordering::Relaxed) / (1024 * 1024),
                LIVE_ALLOCS.load(Ordering::Relaxed),
                size
            );
        }
    }
    DkResult::DkResult_Success
}

unsafe extern "C" fn cb_free(_user: *mut c_void, mem: *mut c_void) {
    if mem.is_null() {
        return;
    }
    // SAFETY: mem was produced by cb_alloc, so the two usize header words immediately before it are
    // the stored original malloc pointer and requested size.
    let (raw, size) = unsafe {
        let header = (mem as *mut usize).sub(2);
        (header.read() as *mut c_void, header.add(1).read())
    };
    let _ = LIVE_BYTES.try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| {
        Some(cur.saturating_sub(size))
    });
    let _ = LIVE_ALLOCS.try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| Some(cur.saturating_sub(1)));
    // SAFETY: raw is the original non-null pointer returned by malloc in cb_alloc, freed once here.
    unsafe { free(raw) };
}

pub(crate) fn log_summary() {
    log::info!(
        "deko3d cbAlloc summary: live={} MiB peak={} MiB live_allocs={} total_allocs={} failures={}",
        LIVE_BYTES.load(Ordering::Relaxed) / (1024 * 1024),
        PEAK_BYTES.load(Ordering::Relaxed) / (1024 * 1024),
        LIVE_ALLOCS.load(Ordering::Relaxed),
        TOTAL_ALLOCS.load(Ordering::Relaxed),
        FAILURES.load(Ordering::Relaxed)
    );
}
