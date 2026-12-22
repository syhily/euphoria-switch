use core::cell::UnsafeCell;
use core::ffi::c_char;
use core::ffi::c_int;
use core::ffi::c_void;
use core::sync::atomic::AtomicBool;
use core::sync::atomic::Ordering;

#[allow(dead_code)]
#[repr(C)]
pub(crate) struct ThreadExceptionDump {
    pub error_desc: u32,
    pub pad: [u32; 3],
    pub cpu_gprs: [u64; 29],
    pub fp: u64,
    pub lr: u64,
    pub sp: u64,
    pub pc: u64,
    pub fpu_gprs: [u8; 512],
    pub fpcr: u32,
    pub fpsr: u32,
    pub pstate: u32,
    pub afsr0: u32,
    pub afsr1: u32,
    pub esr: u32,
    pub far: u64,
    pub end_pad: u64,
}

const _: () = assert!(core::mem::size_of::<ThreadExceptionDump>() == 832);
const _: () = assert!(core::mem::offset_of!(ThreadExceptionDump, far) == 816);

unsafe extern "C" {
    fn mkdir(path: *const c_char, mode: u32) -> c_int;
    fn open(path: *const c_char, flags: c_int, ...) -> c_int;
    fn write(fd: c_int, buf: *const c_void, len: usize) -> isize;
    fn close(fd: c_int) -> c_int;
    fn signal(sig: c_int, handler: usize) -> usize;
    fn _exit(status: c_int) -> !;
}

const O_WRONLY_CREAT_TRUNC: c_int = libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC;
const O_WRONLY_CREAT_APPEND: c_int = libc::O_WRONLY | libc::O_CREAT | libc::O_APPEND;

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
        let mut started = false;
        for shift in (0..16).rev() {
            let nibble = ((value >> (shift * 4)) & 0xf) as usize;
            if nibble != 0 || shift == 0 {
                self.push_bytes(&[DIGITS[nibble]]);
                started = true;
            }
        }
        if !started {
            self.push_bytes(b"0");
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
    unsafe {
        // SAFETY: sigaction-compatible signal registration for synchronous fatal signals (SIGABRT=6,
        // SIGSEGV=11, SIGBUS=7, SIGILL=4, SIGFPE=8); handler is a valid extern "C" fn pointer.
        for &sig in &[4, 7, 8, 11] {
            signal(sig, __libc_signal_abort as *const () as usize);
        }
    }
    core::hint::black_box(__libnx_exception_handler as *const core::ffi::c_void);
    core::hint::black_box(diagAbortWithResult as *const core::ffi::c_void);
    core::hint::black_box(abort as *const core::ffi::c_void);
    core::hint::black_box(__wrap_svcBreak as *const core::ffi::c_void);
    core::hint::black_box(core::ptr::addr_of!(__nx_exception_stack_size));
    core::hint::black_box(core::ptr::addr_of!(__nx_exception_stack));
}

fn write_and_exit(buf: &Buffer, append: bool) -> ! {
    unsafe {
        // SAFETY: string literals are NUL-terminated, fd is checked before writing, and the static
        // buffer lives for the whole process. Exit through libnx's __libnx_exit so the OS applet layer
        // sees a normal process exit rather than an abnormal process termination.
        mkdir(c"sdmc:/switch".as_ptr(), 0o777);
        mkdir(c"sdmc:/switch/euphoria".as_ptr(), 0o777);
        let flags = if append {
            O_WRONLY_CREAT_APPEND
        } else {
            O_WRONLY_CREAT_TRUNC
        };
        let fd = open(c"sdmc:/switch/euphoria/error.txt".as_ptr(), flags, 0o666u32);
        if fd >= 0 {
            write(fd, buf.bytes.as_ptr().cast(), buf.len);
            close(fd);
        }
        _exit(0);
    }
}

fn exit_cleanly() -> ! {
    unsafe {
        // SAFETY: _exit routes through libnx __libnx_exit and applet SelfExit (normal process exit).
        _exit(0)
    }
}

extern "C" fn __libc_signal_abort(_sig: c_int) -> ! {
    if HANDLER_ENTERED.swap(true, Ordering::SeqCst) {
        exit_cleanly();
    }
    // SAFETY: process terminates inside write_and_exit, so the static buffer has exclusive lifetime.
    let buf = unsafe { &mut *BUFFER.0.get() };
    *buf = Buffer::new();
    buf.push_str("fatal signal caught\n");
    write_and_exit(buf, false);
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn diagAbortWithResult(result: u32) -> ! {
    // SAFETY: process terminates inside write_and_exit, so the static buffer has exclusive lifetime.
    let buf = unsafe { &mut *BUFFER.0.get() };
    *buf = Buffer::new();
    buf.push_str("diagAbortWithResult\nresult=");
    buf.push_hex(u64::from(result));
    buf.push_str("\nmodule=");
    buf.push_usize_decimal((result & 0x1ff) as usize);
    buf.push_str("\ndescription=");
    buf.push_usize_decimal(((result >> 9) & 0x1fff) as usize);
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
        exit_cleanly();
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
    let kind = match d.error_desc {
        0x100 => " (instruction_abort)\n",
        0x101 => " (instruction_abort_other)\n",
        0x102 => " (misaligned_pc)\n",
        0x103 => " (misaligned_sp)\n",
        0x104 => " (uncategorized_trap)\n",
        0x106 => " (data_abort)\n",
        0x301 => " (bad_svc)\n",
        _ => " (unknown)\n",
    };
    buf.push_str(kind);
    buf.push_str("pc=");
    buf.push_hex(d.pc);
    buf.push_str("\nlr=");
    buf.push_hex(d.lr);
    buf.push_str("\nsp=");
    buf.push_hex(d.sp);
    buf.push_str("\nfar=");
    buf.push_hex(d.far);
    buf.push_str("\nesr=");
    buf.push_hex(u64::from(d.esr));
    buf.push_str("\n");
    for (index, &value) in d.cpu_gprs.iter().enumerate() {
        buf.push_str("x");
        buf.push_usize_decimal(index);
        buf.push_str("=");
        buf.push_hex(value);
        buf.push_str("\n");
    }
    write_and_exit(buf, false);
}
