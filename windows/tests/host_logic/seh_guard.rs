use euphoria_windows::seh_guard::module_name_for_address;
use euphoria_windows::seh_guard::run_guarded;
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
