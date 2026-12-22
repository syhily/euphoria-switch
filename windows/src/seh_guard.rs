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

#[cfg(test)]
mod tests {
    #[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
    use windows_sys::Win32::System::Diagnostics::Debug::AddVectoredExceptionHandler;
    #[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
    use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_CONTINUE_EXECUTION;
    #[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
    use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_CONTINUE_SEARCH;
    #[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
    use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS;
    #[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
    use windows_sys::Win32::System::Diagnostics::Debug::RaiseException;
    #[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
    use windows_sys::Win32::System::Diagnostics::Debug::RemoveVectoredExceptionHandler;

    use super::module_name_for_address;
    use super::run_guarded;

    #[test]
    fn ok_value_passes_through() {
        let got = run_guarded(|| Ok::<_, String>(42u32));
        assert_eq!(got.ok(), Some(42));
    }

    #[test]
    fn err_value_passes_through() {
        let got = run_guarded(|| Err::<u32, _>("boom".to_string()));
        assert_eq!(got.err().as_deref(), Some("boom"));
    }

    #[test]
    fn panic_is_reported_without_unwinding_test_runner() {
        let got = run_guarded(|| -> Result<u32, String> { panic!("native guard panic") });
        assert_eq!(got.err().as_deref(), Some("GPU 初始化过程发生内部 panic"));
    }

    #[test]
    fn module_name_fallback_for_null_address() {
        assert!(!module_name_for_address(0).is_empty());
    }

    #[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
    #[test]
    fn handled_exceptions_are_caught_and_nested_guards_still_work() {
        for expected_code in [0xc000001du32, 0xc0000094] {
            let outer = run_guarded(|| {
                let inner = run_guarded(|| -> Result<u32, String> {
                    raise_test_exception(expected_code);
                    Ok(1)
                });
                assert!(
                    inner
                        .err()
                        .is_some_and(|e| e.contains(&format!("0x{expected_code:08X}")))
                );
                Ok::<_, String>(7u32)
            });
            assert_eq!(outer.ok(), Some(7));
        }

        let access_violation = run_guarded(|| -> Result<u32, String> {
            // SAFETY: reading address 0 on Windows raises STATUS_ACCESS_VIOLATION (0xC0000005), which the active
            // vectored guard captures and turns into Err.
            unsafe {
                std::ptr::read_volatile(std::ptr::null::<u32>());
            }
            Ok(2)
        });
        assert!(access_violation.err().is_some_and(|e| e.contains("0xC0000005")));

        let after = run_guarded(|| Ok::<_, String>(99u32));
        assert_eq!(after.ok(), Some(99));
    }

    #[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
    fn raise_test_exception(code: u32) {
        match code {
            0xc000001d => {
                #[cfg(target_arch = "x86_64")]
                // SAFETY: ud2 raises STATUS_ILLEGAL_INSTRUCTION synchronously without touching memory.
                unsafe {
                    core::arch::asm!("ud2", options(nomem, nostack));
                }
                #[cfg(target_arch = "aarch64")]
                // SAFETY: udf #0 raises STATUS_ILLEGAL_INSTRUCTION synchronously without touching memory.
                unsafe {
                    core::arch::asm!("udf #0", options(nomem, nostack));
                }
            }
            0xc0000094 => {
                #[cfg(target_arch = "x86_64")]
                // SAFETY: div by a zero register raises STATUS_INTEGER_DIVIDE_BY_ZERO synchronously.
                unsafe {
                    core::arch::asm!(
                        "xor edx, edx",
                        "mov eax, 1",
                        "div edx",
                        out("eax") _,
                        out("edx") _,
                        options(nostack),
                    );
                }
                #[cfg(target_arch = "aarch64")]
                // SAFETY: RaiseException with a custom code is handled only by tests below; integer divide-by-zero
                // is delivered through RaiseException because AArch64 UDIV returns 0 on zero divisor.
                unsafe {
                    RaiseException(code, 0, 0, std::ptr::null());
                }
            }
            other => {
                // SAFETY: RaiseException with flags=0 delivers a continuable exception with the given code.
                unsafe {
                    RaiseException(other, 0, 0, std::ptr::null());
                }
            }
        }
    }

    #[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
    #[test]
    fn non_guard_exception_codes_fall_through_to_other_handlers() {
        const CUSTOM_CODE: u32 = 0xe0000001;
        unsafe extern "system" fn swallow_custom(info: *mut EXCEPTION_POINTERS) -> i32 {
            // SAFETY: Windows passes a valid EXCEPTION_POINTERS pointer for the callback duration.
            let info = unsafe { info.as_ref() };
            let rec = info.and_then(|p| {
                // SAFETY: p is a non-null reference obtained from info above.
                unsafe { p.ExceptionRecord.as_ref() }
            });
            if let Some(rec) = rec
                && rec.ExceptionCode as u32 == CUSTOM_CODE
            {
                return EXCEPTION_CONTINUE_EXECUTION;
            }
            EXCEPTION_CONTINUE_SEARCH
        }

        let reached_after_raise = run_guarded(|| -> Result<bool, String> {
            // SAFETY: handler is a valid extern "system" function; first=0 appends it after our guard's handler.
            let h = unsafe { AddVectoredExceptionHandler(0, Some(swallow_custom)) };
            assert!(!h.is_null());
            // SAFETY: RaiseException with flags=0 raises a continuable exception; swallow_custom handles CUSTOM_CODE.
            unsafe {
                RaiseException(CUSTOM_CODE, 0, 0, std::ptr::null());
                RemoveVectoredExceptionHandler(h);
            }
            Ok(true)
        });
        assert_eq!(reached_after_raise.ok(), Some(true));
    }
}
