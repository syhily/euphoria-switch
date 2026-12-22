#[cfg(windows)]
use std::cell::Cell;
#[cfg(windows)]
use std::ffi::c_void;

#[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
use windows_sys::Win32::System::Diagnostics::Debug::AddVectoredExceptionHandler;
#[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
use windows_sys::Win32::System::Diagnostics::Debug::CONTEXT;
#[cfg(all(windows, target_arch = "x86_64"))]
use windows_sys::Win32::System::Diagnostics::Debug::CONTEXT_FULL_AMD64;
#[cfg(all(windows, target_arch = "aarch64"))]
use windows_sys::Win32::System::Diagnostics::Debug::CONTEXT_FULL_ARM64;
#[cfg(all(windows, target_arch = "x86_64"))]
use windows_sys::Win32::System::Diagnostics::Debug::CONTEXT_SEGMENTS_AMD64;
#[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_CONTINUE_EXECUTION;
#[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_CONTINUE_SEARCH;
#[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS;
#[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
use windows_sys::Win32::System::Diagnostics::Debug::RemoveVectoredExceptionHandler;
#[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureContext;
#[cfg(windows)]
use windows_sys::Win32::System::LibraryLoader::GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS;
#[cfg(windows)]
use windows_sys::Win32::System::LibraryLoader::GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
#[cfg(windows)]
use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
#[cfg(windows)]
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleExW;

#[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
#[repr(C, align(16))]
struct AlignedContext(CONTEXT);

#[cfg(all(windows, target_arch = "x86_64"))]
const _: () = {
    assert!(core::mem::size_of::<AlignedContext>() == 1232);
    assert!(core::mem::align_of::<AlignedContext>() == 16);
    assert!(core::mem::offset_of!(CONTEXT, Rsp) == 0x98);
    assert!(core::mem::offset_of!(CONTEXT, Rip) == 0xf8);
};

#[cfg(all(windows, target_arch = "aarch64"))]
const _: () = {
    assert!(core::mem::size_of::<AlignedContext>() == 912);
    assert!(core::mem::align_of::<AlignedContext>() == 16);
    assert!(core::mem::offset_of!(CONTEXT, Sp) == 0x100);
    assert!(core::mem::offset_of!(CONTEXT, Pc) == 0x108);
};

#[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
struct GuardFrame {
    context: AlignedContext,
    code: Cell<u32>,
    addr: Cell<usize>,
}

#[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
thread_local! {
    static ACTIVE_GUARD: Cell<*mut GuardFrame> = const { Cell::new(std::ptr::null_mut()) };
}

#[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
struct GuardRegistration {
    handle: *mut c_void,
    prev: *mut GuardFrame,
}

#[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
impl Drop for GuardRegistration {
    fn drop(&mut self) {
        ACTIVE_GUARD.with(|slot| slot.set(self.prev));
        // SAFETY: handle was returned by a successful AddVectoredExceptionHandler call on this thread; ACTIVE_GUARD is
        // restored before removing the handler so re-entrant faults fall through to other handlers.
        unsafe {
            RemoveVectoredExceptionHandler(self.handle);
        }
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
const CAPTURE_CONTEXT_FLAGS: u32 = CONTEXT_FULL_AMD64 | CONTEXT_SEGMENTS_AMD64;
#[cfg(all(windows, target_arch = "aarch64"))]
const CAPTURE_CONTEXT_FLAGS: u32 = CONTEXT_FULL_ARM64;

#[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
unsafe extern "system" fn guard_vectored_handler(info: *mut EXCEPTION_POINTERS) -> i32 {
    // SAFETY: Windows passes a valid EXCEPTION_POINTERS pointer that stays alive for the whole vectored callback.
    let Some(info) = (unsafe { info.as_ref() }) else {
        return EXCEPTION_CONTINUE_SEARCH;
    };
    // SAFETY: ExceptionRecord is non-null checked here before dereferencing the pointer owned by info.
    let rec = unsafe { info.ExceptionRecord.as_ref() };
    // SAFETY: ContextRecord is non-null checked here before dereferencing the pointer owned by info.
    let ctx = unsafe { info.ContextRecord.as_mut() };
    let (Some(rec), Some(ctx)) = (rec, ctx) else {
        return EXCEPTION_CONTINUE_SEARCH;
    };
    let code = rec.ExceptionCode as u32;
    if !matches!(code, 0xc0000005 | 0xc000001d | 0xc0000094 | 0xc0000374 | 0xc00000fd) {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    ACTIVE_GUARD.with(|slot| {
        // SAFETY: slot holds a pointer to a GuardFrame owned by an enclosing run_seh_guarded stack frame on this
        // thread that remains alive until its registration is dropped.
        let Some(frame) = (unsafe { slot.get().as_mut() }) else {
            return EXCEPTION_CONTINUE_SEARCH;
        };
        frame.code.set(code);
        frame.addr.set(rec.ExceptionAddress as usize);
        *ctx = frame.context.0;
        ctx.ContextFlags = CAPTURE_CONTEXT_FLAGS;
        EXCEPTION_CONTINUE_EXECUTION
    })
}

pub fn run_guarded<F, R>(f: F) -> Result<R, String>
where
    F: FnOnce() -> Result<R, String>,
    R: 'static,
{
    struct GuardScope;
    impl Drop for GuardScope {
        fn drop(&mut self) {
            crate::crash::pop_expected_fallback();
        }
    }
    crate::crash::push_expected_fallback();
    let _scope = GuardScope;

    #[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        run_seh_guarded(f)
    }

    #[cfg(not(all(windows, any(target_arch = "x86_64", target_arch = "aarch64"))))]
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(result) => result,
        Err(_) => Err("GPU 初始化过程发生内部 panic".to_string()),
    }
}

#[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
fn run_seh_guarded<F, R>(f: F) -> Result<R, String>
where
    F: FnOnce() -> Result<R, String>,
    R: 'static,
{
    let mut frame = GuardFrame {
        // SAFETY: zeroed CONTEXT is a valid buffer before RtlCaptureContext writes it.
        context: AlignedContext(unsafe { std::mem::zeroed() }),
        code: Cell::new(0),
        addr: Cell::new(0),
    };
    frame.context.0.ContextFlags = CAPTURE_CONTEXT_FLAGS;
    let prev = ACTIVE_GUARD.with(|slot| {
        let prev = slot.get();
        slot.set(std::ptr::from_mut(&mut frame));
        prev
    });
    // SAFETY: guard_vectored_handler is a valid extern "system" function pointer.
    let handle = unsafe { AddVectoredExceptionHandler(1, Some(guard_vectored_handler)) };
    if handle.is_null() {
        ACTIVE_GUARD.with(|slot| slot.set(prev));
        return match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
            Ok(result) => result,
            Err(_) => Err("GPU 初始化过程发生内部 panic".to_string()),
        };
    }
    let registration = GuardRegistration { handle, prev };

    // SAFETY: AlignedContext is repr(C, align(16)) and has the exact Windows CONTEXT size and field offsets asserted
    // at compile time above; frame.context is a writable stack buffer that outlives the synchronous call. On exception
    // the vectored handler restores this exact saved context (Rip and Rsp belong to this run_seh_guarded frame, which
    // is still live), so control resumes right here with registration and _scope intact and skips running f again.
    unsafe {
        RtlCaptureContext(&mut frame.context.0);
    }

    if frame.code.get() != 0 {
        let code = frame.code.get();
        let addr = frame.addr.get();
        drop(registration);
        return Err(frame_error(code, addr));
    }

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    drop(registration);
    match result {
        Ok(r) => r,
        Err(_) => Err("GPU 初始化过程发生内部 panic".to_string()),
    }
}

#[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
fn frame_error(code: u32, addr: usize) -> String {
    let module = module_name_for_address(addr);
    format!("GPU 原生异常 0x{code:08X}（模块 {module}，指令地址 0x{addr:X}）")
}

pub fn module_name_for_address(addr: usize) -> String {
    #[cfg(not(windows))]
    let _ = addr;
    #[cfg(windows)]
    // SAFETY: module points to a local stack slot; GetModuleHandleExW with FROM_ADDRESS only queries module handles and
    // addr is cast from an instruction pointer.
    unsafe {
        let mut module: *mut c_void = std::ptr::null_mut();
        if GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            addr as *const u16,
            &mut module,
        ) != 0
            && !module.is_null()
        {
            let mut buf = [0u16; 512];
            let n = GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32);
            if n > 0 {
                return String::from_utf16_lossy(&buf[..n as usize]);
            }
        }
    }
    "unknown".to_string()
}
