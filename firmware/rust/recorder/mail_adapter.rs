//! The platform treats each owned queue item as opaque bytes. No other
//! producer is permitted, and both endpoints use the same Rust layout.
use super::mail::Item;
use core::ptr;

unsafe extern "C" {
    fn coffee_telemetry_offer(item: *const (), depth: Option<&mut u32>) -> i32;
    #[link_name = "coffee_telemetry_depth"]
    pub(super) safe fn depth() -> i32;
}

#[unsafe(no_mangle)]
extern "C" fn coffee_telemetry_item_bytes() -> usize {
    size_of::<Item>()
}

pub(super) fn offer(item: &Item, depth: Option<&mut u32>) -> Option<bool> {
    // SAFETY: queue send copies exactly item_bytes synchronously. An
    // unpublished queue and a full queue have distinct loss semantics.
    match unsafe { coffee_telemetry_offer(ptr::from_ref(item).cast(), depth) } {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    }
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
mod task {
    use super::{Item, ptr};
    use crate::recorder::telemetry::State;
    use core::{
        ffi::{CStr, c_char},
        mem::MaybeUninit,
    };

    unsafe extern "C" {
        fn coffee_telemetry_receive(item: *mut (), wait_ms: u32) -> bool;
        fn coffee_startup_diagnostics_worker(
            stage: *const c_char,
            task: *const c_char,
            status: *const c_char,
            error: *const c_char,
        );
        fn coffee_telemetry_signal();
    }

    pub(in crate::recorder) fn milestone(stage: &CStr, status: &CStr) {
        // SAFETY: diagnostics copy the strings synchronously before the
        // startup supervisor is released to persist its checkpoint.
        unsafe {
            coffee_startup_diagnostics_worker(
                stage.as_ptr(),
                c"telemetry".as_ptr(),
                status.as_ptr(),
                ptr::null(),
            );
            coffee_telemetry_signal();
        }
    }

    pub(in crate::recorder) fn receive(slot: &mut MaybeUninit<Item>, wait: u32) -> Option<&Item> {
        // SAFETY: the queue is private to Item producers. Success copies
        // a complete, initialized variant into this disjoint task slot.
        unsafe {
            if coffee_telemetry_receive(slot.as_mut_ptr().cast(), wait) {
                Some(slot.assume_init_ref())
            } else {
                None
            }
        }
    }

    struct Task {
        state: State,
        slot: MaybeUninit<Item>,
    }
    const _: () = assert!(align_of::<Task>() <= 8);

    #[unsafe(no_mangle)]
    extern "C" fn coffee_telemetry_bytes() -> usize {
        size_of::<Task>()
    }

    // SAFETY: boot transfers one exclusive zero-filled PSRAM allocation.
    // State contains only zero-valid scalars, arrays and empty optional
    // callbacks on the host. The uninitialized slot is never inspected
    // before receive succeeds. No reference is retained by the creator.
    #[cfg(target_arch = "xtensa")]
    #[unsafe(no_mangle)]
    unsafe extern "C" fn coffee_telemetry_task(task: &mut Task) -> ! {
        task.state.start();
        loop {
            task.state.turn(&mut task.slot);
        }
    }

    #[cfg(not(target_arch = "xtensa"))]
    #[unsafe(no_mangle)]
    unsafe extern "C" fn coffee_test_telemetry_start(task: &mut Task) {
        task.state.start()
    }

    #[cfg(not(target_arch = "xtensa"))]
    #[unsafe(no_mangle)]
    unsafe extern "C" fn coffee_test_telemetry_turn(task: &mut Task) {
        task.state.turn(&mut task.slot)
    }
}
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(super) use task::{milestone, receive};
