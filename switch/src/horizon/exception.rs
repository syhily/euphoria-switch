use core::cell::UnsafeCell;
use core::sync::atomic::AtomicBool;
use core::sync::atomic::Ordering;

use yu_nx::bindings::ThreadExceptionDump;
use yu_nx::bindings::svcExitProcess;

const O_WRONLY_CREAT_TRUNC: core::ffi::c_int = libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC;
const O_WRONLY_CREAT_APPEND: core::ffi::c_int = libc::O_WRONLY | libc::O_CREAT | libc::O_APPEND;

struct Buffer {
    bytes: [u8; 4096],
    len: usize,
}

impl Buffer {
    const fn new() -> Self {
        Self {
            bytes: [0u8; 4096],
            len: 0,
        }
    }

    fn push_bytes(&mut self, data: &[u8]) {
        for &b in data {
            if self.len < self.bytes.len() {
                self.bytes[self.len] = b;
                self.len += 1;
            }
        }
    }

    fn push_str(&mut self, text: &str) {
        self.push_bytes(text.as_bytes());
    }

    fn push_hex(&mut self, value: u64) {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        self.push_str("0x");
        for shift in (0..16).rev() {
            let nibble = ((value >> (shift * 4)) & 0xf) as usize;
            self.push_bytes(&[DIGITS[nibble]]);
        }
    }

    fn push_usize_decimal(&mut self, mut value: usize) {
        let mut digits = [0u8; 20];
        let mut count = 0;
        loop {
            digits[count] = b'0' + (value % 10) as u8;
            count += 1;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        while count > 0 {
            count -= 1;
            self.push_bytes(&digits[count..count + 1]);
        }
    }
}

struct StaticBuffer(UnsafeCell<Buffer>);
// SAFETY: access is confined to fatal termination handlers that never return to caller code.
unsafe impl Sync for StaticBuffer {}

static BUFFER: StaticBuffer = StaticBuffer(UnsafeCell::new(Buffer::new()));
static HANDLER_ENTERED: AtomicBool = AtomicBool::new(false);

// libnx defaults __nx_exception_stack to 0x400 bytes and __nx_exception_stack_size to 0x400;
// override both together so exception.s computes sp = base + size within the same allocation.
#[repr(C, align(16))]
pub(crate) struct ExceptionStackBytes(pub [u8; 0x8000]);

#[unsafe(no_mangle)]
pub(crate) static mut __nx_exception_stack: ExceptionStackBytes = ExceptionStackBytes([0u8; 0x8000]);

#[unsafe(no_mangle)]
pub(crate) static __nx_exception_stack_size: usize = 0x8000;

pub fn install_exception_handler() {
    core::hint::black_box(__libnx_exception_handler as *const core::ffi::c_void);
    core::hint::black_box(diagAbortWithResult as *const core::ffi::c_void);
    core::hint::black_box(abort as *const core::ffi::c_void);
    core::hint::black_box(__wrap_svcBreak as *const core::ffi::c_void);
    core::hint::black_box(core::ptr::addr_of!(__nx_exception_stack_size));
    core::hint::black_box(core::ptr::addr_of!(__nx_exception_stack));
}

pub fn immediate_exit() -> ! {
    unsafe {
        // SAFETY: svcExitProcess terminates the calling process immediately via Horizon SVC 0x7, avoiding
        // libnx's _appletExitProcess infinite sleep loop when system teardown is already wedged.
        svcExitProcess()
    }
}

fn write_and_exit(buf: &Buffer, append: bool) -> ! {
    unsafe {
        // SAFETY: string literals are NUL-terminated, fd is checked before writing, and the static
        // buffer lives for the whole process.
        libc::mkdir(c"sdmc:/switch".as_ptr(), 0o777);
        libc::mkdir(c"sdmc:/switch/euphoria".as_ptr(), 0o777);
        let flags = if append {
            O_WRONLY_CREAT_APPEND
        } else {
            O_WRONLY_CREAT_TRUNC
        };
        let fd = libc::open(c"sdmc:/switch/euphoria/error.txt".as_ptr(), flags, 0o666u32);
        if fd >= 0 {
            libc::write(fd, buf.bytes.as_ptr().cast(), buf.len);
            libc::close(fd);
        }
        immediate_exit()
    }
}

unsafe extern "C" {
    #[link_name = "_ZN2dk6detail10RaiseErrorE8DkResult"]
    fn dk_raise_error(code: u32) -> !;
}

#[unsafe(naked)]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn diagAbortWithResult(_result: u32) -> ! {
    // AAPCS64: capture LR and the incoming stack pointer before the Rust prologue replaces x29.
    core::arch::naked_asm!("mov x1, x30", "mov x2, sp", "b {}", sym report_result);
}

unsafe extern "C" fn report_result(result: u32, lr: usize, stack: *const u64) -> ! {
    if HANDLER_ENTERED.swap(true, Ordering::SeqCst) {
        immediate_exit();
    }
    // SAFETY: process terminates inside write_and_exit, so the static buffer has exclusive lifetime.
    let buf = unsafe { &mut *BUFFER.0.get() };
    *buf = Buffer::new();
    buf.push_str("diagAbortWithResult\nresult=");
    buf.push_hex(u64::from(result));
    buf.push_str("\nmodule=");
    buf.push_usize_decimal((result & 0x1ff) as usize);
    buf.push_str("\ndescription=");
    buf.push_usize_decimal(((result >> 9) & 0x1fff) as usize);
    if result & 0x1ff == 359 {
        let raise = dk_raise_error as *const () as usize;
        let offset = lr.wrapping_sub(raise);
        buf.push_str("\nraise_lr_off=");
        buf.push_hex(offset as u64);
        // libdeko3d.a RaiseError saves x29/x30 at SP and calls diagAbortWithResult at +0x14.
        if offset == 0x18 {
            // SAFETY: The verified RaiseError call site has a live two-word stack record at entry SP.
            let caller = unsafe { stack.add(1).read() };
            buf.push_str("\nraise_caller_off=");
            buf.push_hex(caller.wrapping_sub(raise as u64));
        }
    }
    buf.push_str("\n");
    write_and_exit(buf, false);
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn abort() -> ! {
    // SAFETY: process terminates inside write_and_exit, so the static buffer has exclusive lifetime.
    let buf = unsafe { &mut *BUFFER.0.get() };
    *buf = Buffer::new();
    buf.push_str("abort() called\n");
    write_and_exit(buf, true);
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn __wrap_svcBreak(reason: u32, addr: usize, size: usize) -> ! {
    let lr: u64;
    unsafe {
        // SAFETY: reading the link register to record the svcBreak call site before exiting.
        core::arch::asm!("mov {}, x30", out(reg) lr, options(nostack, preserves_flags));
    }
    // SAFETY: process terminates inside write_and_exit, so the static buffer has exclusive lifetime.
    let buf = unsafe { &mut *BUFFER.0.get() };
    *buf = Buffer::new();
    buf.push_str("svcBreak\nreason=");
    buf.push_hex(u64::from(reason));
    buf.push_str("\naddr=");
    buf.push_hex(addr as u64);
    buf.push_str("\nsize=");
    buf.push_usize_decimal(size);
    buf.push_str("\nlr=");
    buf.push_hex(lr);
    buf.push_str("\n");
    write_and_exit(buf, false);
}

#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn __libnx_exception_handler(dump: *const ThreadExceptionDump) {
    if HANDLER_ENTERED.swap(true, Ordering::SeqCst) {
        immediate_exit();
    }
    // SAFETY: process terminates inside write_and_exit, so the static buffer has exclusive lifetime
    // and is not allocated on the small CPU exception stack.
    let buf = unsafe { &mut *BUFFER.0.get() };
    *buf = Buffer::new();
    // SAFETY: zeroed value is a valid ThreadExceptionDump; libnx passes & __nx_exceptiondump.
    let empty: ThreadExceptionDump = unsafe { core::mem::zeroed() };
    // SAFETY: dump is provided by libnx's exception entry and outlives this non-returning call.
    let d: &ThreadExceptionDump = unsafe { dump.as_ref().unwrap_or(&empty) };
    buf.push_str("fatal cpu exception\nerror_desc=");
    buf.push_hex(u64::from(d.error_desc));
    buf.push_str(" (");
    buf.push_str(crate::exception_kind_label(d.error_desc));
    buf.push_str(")\n");
    // SAFETY: libnx fills the register dump for the faulting AArch64 thread, so the 64-bit view of every
    // CpuRegister is initialized.
    unsafe {
        buf.push_str("pc=");
        buf.push_hex(d.pc.x);
        buf.push_str("\nlr=");
        buf.push_hex(d.lr.x);
        buf.push_str("\nsp=");
        buf.push_hex(d.sp.x);
        buf.push_str("\nfar=");
        buf.push_hex(d.far.x);
        buf.push_str("\nesr=");
        buf.push_hex(u64::from(d.esr));
        buf.push_str("\n");
        for (index, reg) in d.cpu_gprs.iter().enumerate() {
            buf.push_str("x");
            buf.push_usize_decimal(index);
            buf.push_str("=");
            buf.push_hex(reg.x);
            buf.push_str("\n");
        }
    }
    write_and_exit(buf, false);
}
