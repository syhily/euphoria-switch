use core::arch::asm;
use core::ffi::c_void;

use libc::{pthread_attr_t, pthread_t};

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

fn set_thread_pointer() {
    let pointer = unsafe { __aarch64_read_tp() };
    unsafe {
        asm!(
            "msr tpidr_el0, {0}",
            in(reg) pointer,
            options(nostack, preserves_flags)
        );
    }
}

extern "C" fn trampoline(opaque: *mut c_void) -> *mut c_void {
    let start = unsafe { Box::from_raw(opaque.cast::<Start>()) };
    set_thread_pointer();
    (start.start)(start.argument)
}

#[no_mangle]
extern "C" fn __wrap_pthread_create(
    thread: *mut pthread_t,
    attribute: *const pthread_attr_t,
    start: extern "C" fn(*mut c_void) -> *mut c_void,
    argument: *mut c_void,
) -> libc::c_int {
    let context = Box::into_raw(Box::new(Start { start, argument }));
    let result = unsafe { __real_pthread_create(thread, attribute, trampoline, context.cast()) };
    if result != 0 {
        unsafe { drop(Box::from_raw(context)) };
    }
    result
}

#[no_mangle]
extern "C" fn __wrap_pthread_atfork(
    _prepare: Option<extern "C" fn()>,
    _parent: Option<extern "C" fn()>,
    _child: Option<extern "C" fn()>,
) -> libc::c_int {
    0
}

extern "C" fn exit_through_applet() {
    unsafe {
        __nx_applet_exit_mode = 1;
        __libnx_exit(0);
    }
}

extern "C" fn main_thread_pointer() {
    set_thread_pointer();
    unsafe { libc::atexit(exit_through_applet) };
}

#[used]
#[link_section = ".init_array.00101"]
static MAIN_THREAD_POINTER: extern "C" fn() = main_thread_pointer;
