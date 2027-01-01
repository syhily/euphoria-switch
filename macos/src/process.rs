use core::ptr::addr_of;
use std::mem::size_of;

use crate::bindings::TASK_VM_INFO;
use crate::bindings::integer_t;
use crate::bindings::mach_port_t;
use crate::bindings::mach_task_self_;
use crate::bindings::mach_vm_size_t;
use crate::bindings::mstats;
use crate::bindings::task_info;
use crate::bindings::task_threads;
use crate::bindings::task_vm_info;
use crate::bindings::thread_act_array_t;
use crate::bindings::vm_address_t;
use crate::bindings::vm_deallocate;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProcessMemory {
    pub resident_bytes: mach_vm_size_t,

    pub footprint_bytes: mach_vm_size_t,

    pub virtual_bytes: mach_vm_size_t,

    pub compressed_bytes: mach_vm_size_t,

    pub malloc_live_bytes: usize,
}

#[must_use]
pub fn process_memory() -> Option<ProcessMemory> {
    let mut info: task_vm_info = {
        // SAFETY: task_vm_info is a plain struct of integer fields and zero is a valid value for every field.
        unsafe { std::mem::zeroed() }
    };
    let mut count = (size_of::<task_vm_info>() / size_of::<integer_t>()) as u32;
    // SAFETY: task_info with TASK_VM_INFO fills up to *count integers of the caller-provided task_vm_info buffer.
    let status = unsafe {
        task_info(
            mach_task_self(),
            TASK_VM_INFO,
            std::ptr::from_mut(&mut info).cast(),
            &mut count,
        )
    };
    (status == 0).then_some(ProcessMemory {
        resident_bytes: info.resident_size,
        footprint_bytes: info.phys_footprint,
        virtual_bytes: info.virtual_size,
        compressed_bytes: info.compressed,
        malloc_live_bytes: {
            // mstats reports every malloc zone's live bytes; physical footprint also counts freed pages that
            // the allocator still holds, so the difference is fragmentation rather than live data.
            // SAFETY: mstats takes no arguments and only reads the allocator's own counters.
            unsafe { mstats() }.bytes_used
        },
    })
}

#[must_use]
pub fn thread_count() -> Option<usize> {
    let mut threads: thread_act_array_t = std::ptr::null_mut();
    let mut count: u32 = 0;
    // SAFETY: task_threads returns a vm_allocate'd array of *count thread ports that the caller owns.
    let status = unsafe { task_threads(mach_task_self(), &mut threads, &mut count) };
    if status != 0 {
        return None;
    }
    // SAFETY: the array returned by task_threads is released with vm_deallocate over exactly count *
    // sizeof(mach_port_t) bytes.
    unsafe {
        vm_deallocate(
            mach_task_self(),
            threads.addr() as vm_address_t,
            count as usize * size_of::<mach_port_t>(),
        )
    };
    Some(count as usize)
}

fn mach_task_self() -> mach_port_t {
    // SAFETY: mach_task_self_ is a libsystem send right that stays valid for the whole process lifetime.
    unsafe { addr_of!(mach_task_self_).read() }
}
