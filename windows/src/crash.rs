use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

#[cfg(windows)]
use windows_sys::Win32::System::Diagnostics::Debug::SetUnhandledExceptionFilter;
#[cfg(windows)]
use windows_sys::Win32::System::LibraryLoader::GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS;
#[cfg(windows)]
use windows_sys::Win32::System::LibraryLoader::GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
#[cfg(windows)]
use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
#[cfg(windows)]
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleExW;
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR;
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::MB_OK;
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::MB_SETFOREGROUND;
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::MB_TOPMOST;
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW;

static SUPPORT_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
static CONTEXT_INFO: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
static IN_HANDLER: AtomicBool = AtomicBool::new(false);

thread_local! {
    static EXPECTED_FALLBACK_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

pub fn push_expected_fallback() {
    EXPECTED_FALLBACK_DEPTH.with(|c| c.set(c.get().saturating_add(1)));
}

pub fn pop_expected_fallback() {
    EXPECTED_FALLBACK_DEPTH.with(|c| c.set(c.get().saturating_sub(1)));
}

pub fn catch_expected<F, T>(f: F) -> Result<T, String>
where
    F: FnOnce() -> T + std::panic::UnwindSafe,
{
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            EXPECTED_FALLBACK_DEPTH.with(|c| c.set(c.get().saturating_sub(1)));
        }
    }
    EXPECTED_FALLBACK_DEPTH.with(|c| c.set(c.get().saturating_add(1)));
    let _guard = Reset;
    std::panic::catch_unwind(f).map_err(|payload| {
        if let Some(s) = payload.downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = payload.downcast_ref::<String>() {
            s.clone()
        } else {
            "unknown panic payload".to_string()
        }
    })
}

pub fn install(support_dir: PathBuf) {
    let _ = std::fs::create_dir_all(&support_dir);
    let _ = SUPPORT_DIR.set(support_dir);

    let hook_support = SUPPORT_DIR.get().expect("support dir set above");
    std::panic::set_hook(Box::new(move |info| {
        let msg = format!("panic: {info}\n");
        let expected = EXPECTED_FALLBACK_DEPTH.with(|c| c.get()) > 0
            || yu_render::wgpu::device::suppress_precompiled_panic_hook_active();
        if expected {
            log::error!("recoverable panic (falling back): {msg}");
            return;
        }
        report_fatal(hook_support, "Rust panic", &msg);
    }));

    #[cfg(windows)]
    install_seh();
}

pub fn set_context(info: &str) {
    if let Ok(mut guard) = CONTEXT_INFO.lock() {
        *guard = info.to_string();
    }
}

pub fn report_fatal(support: &std::path::Path, title: &str, message: &str) {
    if IN_HANDLER.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = std::fs::create_dir_all(support);
    let ctx = CONTEXT_INFO.lock().map_or_else(|_| String::new(), |g| (*g).clone());
    let boot_stage = std::fs::read_to_string(support.join("boot.txt")).unwrap_or_default();
    let extra = if ctx.is_empty() && boot_stage.is_empty() {
        String::new()
    } else {
        format!("\n--- 诊断上下文 ---\n{boot_stage}{ctx}\n")
    };
    let body = format!("{title}\n\n{message}\n{extra}\n日志目录: {}\n", support.display());
    let _ = std::fs::write(support.join("crash.txt"), &body);
    let _ = std::fs::write(support.join("error.txt"), &body);
    let _ = std::fs::write(support.join("boot.txt"), format!("FATAL {title}: {message}\n"));
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(support.join("euphoria.log"))
    {
        let _ = writeln!(f, "FATAL {title}: {message}");
    }
    show_fatal_box(title, &body);
}

fn show_fatal_box(title: &str, body: &str) {
    #[cfg(not(windows))]
    let _ = (title, body);
    #[cfg(windows)]
    // SAFETY: t and m are NUL-terminated UTF-16 buffers that remain alive for the duration of the synchronous
    // MessageBoxW call.
    unsafe {
        let t: Vec<u16> = format!("Euphoria HD - {title}")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let m: Vec<u16> = body.encode_utf16().chain(std::iter::once(0)).collect();
        MessageBoxW(
            std::ptr::null_mut(),
            m.as_ptr(),
            t.as_ptr(),
            MB_OK | MB_ICONERROR | MB_TOPMOST | MB_SETFOREGROUND,
        );
    }
}

#[cfg(windows)]
fn install_seh() {
    // SAFETY: install_seh runs once at startup to register our own unhandled exception filter function pointer.
    unsafe {
        SetUnhandledExceptionFilter(Some(unhandled_exception_filter));
    }
}

#[cfg(windows)]
unsafe extern "system" fn unhandled_exception_filter(
    info: *const windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS,
) -> i32 {
    use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_CONTINUE_SEARCH;
    use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_EXECUTE_HANDLER;

    let support = SUPPORT_DIR
        .get()
        .cloned()
        .unwrap_or_else(|| std::env::temp_dir().join("EuphoriaCrash"));
    // SAFETY: info is null-checked on the left side of the || operator before dereferencing info.ExceptionRecord.
    if info.is_null() || unsafe { (*info).ExceptionRecord }.is_null() {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    // SAFETY: info and info.ExceptionRecord were null-checked on the preceding guard and Windows keeps them alive for
    // the exception handler duration.
    let rec = unsafe { &*(*info).ExceptionRecord };
    let code = rec.ExceptionCode as u32;
    let addr = rec.ExceptionAddress as usize;

    // SAFETY: module_for_address only queries module metadata by address via GetModuleHandleExW and does not
    // dereference addr as data.
    let module_info = unsafe { module_for_address(addr) };
    let detail = match code {
        0xc0000005 => {
            let op = rec.ExceptionInformation[0];
            let target = rec.ExceptionInformation[1];
            let what = match op {
                0 => "读取",
                1 => "写入",
                8 => "执行",
                _ => "访问",
            };
            format!("访问违例：尝试{what}内存地址 0x{target:X}")
        }
        0xc000001d => "非法指令（CPU 指令不受支持或内存损坏）".to_string(),
        0xc00000fd => "栈溢出（STACK_OVERFLOW）".to_string(),
        0xc0000409 => format!(
            "程序快速失败（FAIL_FAST / STATUS_STACK_BUFFER_OVERRUN，子码 {}）",
            rec.ExceptionInformation[0]
        ),
        0xc0000094 => "整数除以零".to_string(),
        0xc0000374 => "堆内存损坏（STATUS_HEAP_CORRUPTION）".to_string(),
        _ => "未处理的异常".to_string(),
    };
    let msg = format!("{detail}\n异常代码: 0x{code:08X}\n指令地址: 0x{addr:X}\n所属模块: {module_info}\n");
    report_fatal(&support, "程序异常崩溃", &msg);
    EXCEPTION_EXECUTE_HANDLER
}

#[cfg(windows)]
unsafe fn module_for_address(addr: usize) -> String {
    // SAFETY: module points to a local stack slot; GetModuleHandleExW with FROM_ADDRESS only queries module handles and
    // does not dereference addr as data.
    unsafe {
        let mut module: *mut core::ffi::c_void = std::ptr::null_mut();
        let ok = GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            addr as *const u16,
            &mut module,
        );
        if ok == 0 || module.is_null() {
            return "未知（可能已卸载的驱动模块）".to_string();
        }
        let mut buf = [0u16; 512];
        let n = GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32);
        if n == 0 {
            return format!("模块基址 0x{:X}", module as usize);
        }
        let path = String::from_utf16_lossy(&buf[..n as usize]);
        format!(
            "{path} (基址 0x{:X}，偏移 0x{:X})",
            module as usize,
            addr.saturating_sub(module as usize)
        )
    }
}
