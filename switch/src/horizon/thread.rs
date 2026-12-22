use core::arch::asm;
use core::ffi::c_void;

use libc::pthread_attr_t;
use libc::pthread_t;

#[link(name = "nx")]
unsafe extern "C" {
    static mut __nx_applet_exit_mode: u32;
    fn __aarch64_read_tp() -> *mut c_void;
    fn __libnx_exit(code: i32) -> !;
}

unsafe extern "C" {
    fn __real_pthread_create(
        thread: *mut pthread_t,
        attribute: *const pthread_attr_t,
        start: extern "C" fn(*mut c_void) -> *mut c_void,
        argument: *mut c_void,
    ) -> libc::c_int;
}

struct Start {
    start: extern "C" fn(*mut c_void) -> *mut c_void,
    argument: *mut c_void,
}

// External constraint: libnx _EntryWrap stores ELF TLS only in TPIDRRO_EL0+0x1f8, whereas Rust local-exec
// thread_local! reads TPIDR_EL0; copy the per-thread TLS base so pthread workers never share main-thread TLS.
fn set_thread_pointer() {
    // SAFETY: __aarch64_read_tp reads the current thread pointer in the caller thread context.
    let pointer = unsafe { __aarch64_read_tp() };
    unsafe {
        // SAFETY: libnx pthread wrapper sets tpidr_el0 to the thread TLS pointer so SVC/errno accessors use
        // the right TLS.
        asm!(
            "msr tpidr_el0, {0}",
            in(reg) pointer,
            options(nostack, preserves_flags)
        );
    }
}

extern "C" fn trampoline(opaque: *mut c_void) -> *mut c_void {
    // SAFETY: opaque is the unique pointer from Box::into_raw in __wrap_pthread_create owned solely by this
    // trampoline.
    let start = unsafe { Box::from_raw(opaque.cast::<Start>()) };
    set_thread_pointer();
    (start.start)(start.argument)
}

#[unsafe(no_mangle)]
extern "C" fn __wrap_pthread_create(
    thread: *mut pthread_t,
    attribute: *const pthread_attr_t,
    start: extern "C" fn(*mut c_void) -> *mut c_void,
    argument: *mut c_void,
) -> libc::c_int {
    let context = Box::into_raw(Box::new(Start { start, argument }));
    // SAFETY: context is heap-allocated and its ownership transfers to trampoline on success.
    let result = unsafe { __real_pthread_create(thread, attribute, trampoline, context.cast()) };
    if result != 0 {
        // SAFETY: pthread_create failed so trampoline will never run and context has not been reclaimed.
        unsafe { drop(Box::from_raw(context)) };
    }
    result
}

extern "C" fn exit_through_applet() {
    unsafe {
        // SAFETY: __nx_applet_exit_mode is libnx global exit state set at process atexit teardown before __libnx_exit.
        __nx_applet_exit_mode = 1;
        __libnx_exit(0);
    }
}

extern "C" fn main_thread_pointer() {
    set_thread_pointer();
    // SAFETY: exit_through_applet is an extern "C" function with static lifetime.
    unsafe { libc::atexit(exit_through_applet) };
}

#[used]
#[unsafe(link_section = ".init_array.00101")]
static MAIN_THREAD_POINTER: extern "C" fn() = main_thread_pointer;
