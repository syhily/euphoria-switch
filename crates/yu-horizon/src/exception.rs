use core::ffi::c_char;
use core::ffi::c_int;
use core::ffi::c_void;

// libnx ThreadExceptionDump ABI; fields are positioned by hardware exception layout, not all read.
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

#[link(name = "nx")]
unsafe extern "C" {
    fn svcExitProcess() -> !;
}

unsafe extern "C" {
    fn mkdir(path: *const c_char, mode: u32) -> c_int;
    fn open(path: *const c_char, flags: c_int, ...) -> c_int;
    fn write(fd: c_int, buf: *const c_void, len: usize) -> isize;
    fn close(fd: c_int) -> c_int;
}

const O_WRONLY_CREAT_TRUNC: c_int = libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC;

struct Buffer {
    bytes: [u8; 4096],
    len: usize,
}

impl Buffer {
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
                let b = DIGITS[nibble];
                if self.len < self.bytes.len() {
                    self.bytes[self.len] = b;
                    self.len += 1;
                }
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

pub fn install_exception_handler() {
    let handler = __libnx_exception_handler as *const core::ffi::c_void;
    core::hint::black_box(handler);
}

#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn __libnx_exception_handler(dump: *const ThreadExceptionDump) {
    if dump.is_null() {
        unsafe {
            // SAFETY: terminating the process is the only safe recovery without a valid exception dump.
            svcExitProcess()
        };
    }
    // SAFETY: libnx calls __libnx_exception_handler with a pointer to __nx_exceptiondump.
    let dump = unsafe { &*dump };
    let mut buf = Buffer {
        bytes: [0u8; 4096],
        len: 0,
    };
    buf.push_str("fatal cpu exception\nerror_desc=");
    buf.push_hex(u64::from(dump.error_desc));
    buf.push_str(match dump.error_desc {
        0x100 => " (instruction_abort)\n",
        0x101 => " (instruction_abort_other)\n",
        0x102 => " (misaligned_pc)\n",
        0x103 => " (misaligned_sp)\n",
        0x104 => " (uncategorized_trap)\n",
        0x106 => " (data_abort)\n",
        0x301 => " (bad_svc)\n",
        _ => " (unknown)\n",
    });
    buf.push_str("pc=");
    buf.push_hex(dump.pc);
    buf.push_str("\nlr=");
    buf.push_hex(dump.lr);
    buf.push_str("\nsp=");
    buf.push_hex(dump.sp);
    buf.push_str("\nfar=");
    buf.push_hex(dump.far);
    buf.push_str("\nesr=");
    buf.push_hex(u64::from(dump.esr));
    buf.push_str("\npstate=");
    buf.push_hex(u64::from(dump.pstate));
    buf.push_str("\n");
    for (index, &value) in dump.cpu_gprs.iter().enumerate() {
        buf.push_str("x");
        buf.push_usize_decimal(index);
        buf.push_str("=");
        buf.push_hex(value);
        buf.push_str("\n");
    }

    unsafe {
        // SAFETY: string literals are NUL-terminated, fd is checked, buffer slice covers buf.len bytes,
        // and the handler exits via svcExitProcess without touching Rust runtime state.
        mkdir(c"sdmc:/switch".as_ptr(), 0o777);
        mkdir(c"sdmc:/switch/euphoria".as_ptr(), 0o777);
        let fd = open(
            c"sdmc:/switch/euphoria/error.txt".as_ptr(),
            O_WRONLY_CREAT_TRUNC,
            0o666u32,
        );
        if fd >= 0 {
            write(fd, buf.bytes.as_ptr().cast(), buf.len);
            close(fd);
        }
        svcExitProcess();
    }
}
