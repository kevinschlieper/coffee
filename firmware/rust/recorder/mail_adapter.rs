//! The platform treats each owned queue item as opaque bytes. No other
//! producer is permitted, and both endpoints use the same Rust layout.
use super::mail::Item;
use core::{
    ffi::c_void,
    ptr::{self, NonNull},
    sync::atomic::{AtomicPtr, Ordering},
};

type Handle = NonNull<c_void>;

// Storage can preempt its creator. Only a successful creation transfers
// the queues permanently. Until then producers must report unavailable.
static QUEUE: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

fn queue() -> Option<Handle> {
    Handle::new(QUEUE.load(Ordering::Acquire))
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) unsafe fn publish(handle: Handle) {
    QUEUE.store(handle.as_ptr(), Ordering::Release);
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_telemetry_install(handle: *mut c_void) {
    QUEUE.store(handle, Ordering::Release);
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_telemetry_queue() -> Option<Handle> {
    queue()
}

unsafe extern "C" {
    fn coffee_telemetry_offer(queue: Handle, item: *const (), depth: Option<&mut u32>) -> bool;
    fn coffee_telemetry_depth(queue: Handle) -> u32;
}

pub(crate) fn depth() -> i32 {
    // SAFETY: the telemetry queue has a fixed capacity and boot lifetime.
    queue().map_or(-1, |q| unsafe { coffee_telemetry_depth(q) as i32 })
}

#[cfg_attr(not(target_arch = "xtensa"), unsafe(no_mangle))]
pub(crate) extern "C" fn coffee_telemetry_item_bytes() -> usize {
    size_of::<Item>()
}

pub(super) fn offer(item: &Item, depth: Option<&mut u32>) -> Option<bool> {
    // SAFETY: queue send copies exactly item_bytes synchronously. An
    // unpublished queue and a full queue have distinct loss semantics.
    Some(unsafe { coffee_telemetry_offer(queue()?, ptr::from_ref(item).cast(), depth) })
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
mod task {
    use super::{AtomicPtr, Handle, Item, Ordering, c_void, ptr};
    use crate::recorder::telemetry::State;
    use core::{ffi::CStr, mem::MaybeUninit};

    unsafe extern "C" {
        fn coffee_telemetry_receive(queue: super::Handle, item: *mut (), wait_ms: u32) -> bool;
        fn coffee_start_gate() -> Option<Handle>;
        fn coffee_start_wait(gate: Handle) -> bool;
        fn coffee_telemetry_signal(gate: Handle);
    }

    // Two milestones, one consumer. The storage and reader launch
    // phases are distinct. A reader retry keeps the original semaphore.
    static START: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

    pub(crate) fn gate() -> bool {
        // SAFETY: the sole boot owner calls this only until creation
        // succeeds. The RTOS provides permanent, statically backed storage.
        let Some(gate) = (unsafe { coffee_start_gate() }) else {
            return false;
        };
        START.store(gate.as_ptr(), Ordering::Release);
        true
    }

    pub(crate) fn wait() -> bool {
        let gate = Handle::new(START.load(Ordering::Acquire));
        gate.is_some_and(|handle| unsafe { coffee_start_wait(handle) })
    }

    pub(in crate::recorder) fn milestone(stage: &'static CStr, status: &'static CStr) {
        crate::startup::worker(stage, c"telemetry", status, None);
        if let Some(gate) = Handle::new(START.load(Ordering::Acquire)) {
            unsafe { coffee_telemetry_signal(gate) };
        }
    }

    pub(in crate::recorder) fn receive(slot: &mut MaybeUninit<Item>, wait: u32) -> Option<&Item> {
        // SAFETY: the queue is private to Item producers. Success copies
        // a complete, initialized variant into this disjoint task slot.
        unsafe {
            if coffee_telemetry_receive(super::queue()?, slot.as_mut_ptr().cast(), wait) {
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

    #[cfg_attr(not(target_arch = "xtensa"), unsafe(no_mangle))]
    pub(crate) extern "C" fn coffee_telemetry_bytes() -> usize {
        size_of::<Task>()
    }

    // SAFETY: boot transfers one exclusive zero-filled PSRAM allocation.
    // State contains only zero-valid scalars, arrays and empty optional
    // callbacks on the host. The uninitialized slot is never inspected
    // before receive succeeds. No reference is retained by the creator.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn coffee_telemetry_task(task: &mut Task) {
        task.state.start();
        loop {
            #[cfg(not(target_arch = "xtensa"))]
            {
                unsafe extern "C" {
                    safe fn coffee_telemetry_test_wait() -> bool;
                }
                if !coffee_telemetry_test_wait() {
                    return;
                }
            }
            task.state.turn(&mut task.slot);
        }
    }
}
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) use task::{coffee_telemetry_bytes, gate, wait};
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(super) use task::{milestone, receive};
