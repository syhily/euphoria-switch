use std::any::Any;
use std::ffi::c_void;

#[cfg(windows)]
use windows_sys::Win32::System::LibraryLoader::GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS;
#[cfg(windows)]
use windows_sys::Win32::System::LibraryLoader::GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
#[cfg(windows)]
use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
#[cfg(windows)]
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleExW;

unsafe extern "C" {
    fn yu_seh_guard_run(
        f: extern "C" fn(*mut c_void) -> i64,
        ctx: *mut c_void,
        out_code: *mut u32,
        out_addr: *mut *mut c_void,
    ) -> i64;
}

type GuardedThunk<'a> = dyn FnOnce() -> Result<Box<dyn Any>, String> + 'a;

struct ErasedCall<'a> {
    func: Option<Box<GuardedThunk<'a>>>,
    result: Option<Result<Box<dyn Any>, String>>,
}

extern "C" fn erased_trampoline(p: *mut c_void) -> i64 {
    // SAFETY: p is the non-null pointer to a stack `ErasedCall` passed by run_guarded which outlives the synchronous
    // yu_seh_guard_run call.
    unsafe {
        let call = &mut *(p as *mut ErasedCall<'_>);
        if let Some(f) = call.func.take() {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
                Ok(r) => {
                    call.result = Some(r);
                    0
                }
                Err(_) => -1,
            }
        } else {
            -1
        }
    }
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
    let mut call = ErasedCall {
        func: Some(Box::new(move || f().map(|r| Box::new(r) as Box<dyn Any>))),
        result: None,
    };
    let mut code: u32 = 0;
    let mut addr: *mut c_void = std::ptr::null_mut();
    // SAFETY: call, code, and addr are valid stack allocations living on this stack frame across the synchronous
    // yu_seh_guard_run invocation.
    unsafe {
        yu_seh_guard_run(
            erased_trampoline,
            std::ptr::from_mut(&mut call).cast::<c_void>(),
            &mut code,
            &mut addr,
        );
    }
    if code != 0 {
        let module = module_name_for_address(addr as usize);
        return Err(format!(
            "GPU 原生异常 0x{code:08X}（模块 {module}，指令地址 0x{:X}）",
            addr as usize
        ));
    }
    match call.result.take() {
        Some(Ok(boxed)) => boxed
            .downcast::<R>()
            .map(|b| *b)
            .map_err(|_| "GPU 初始化返回类型错误".to_string()),
        Some(Err(e)) => Err(e),
        None => Err("GPU 初始化过程发生内部 panic".to_string()),
    }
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
