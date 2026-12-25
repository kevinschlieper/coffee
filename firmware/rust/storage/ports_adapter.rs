//! Boot can revoke an unsuccessful allocation only before storage exists.
//! Entry can preempt creation, so the first task entry and the successful
//! return both publish the same permanent endpoints.
use core::{
    ffi::c_void,
    ptr::{NonNull, null_mut},
    sync::atomic::{AtomicBool, AtomicPtr, Ordering},
};

type Handle = NonNull<c_void>;
static ONLINE: AtomicBool = AtomicBool::new(false);
static EVENTS: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) unsafe fn bind(events: Handle) {
    EVENTS.store(events.as_ptr(), Ordering::Release);
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) unsafe fn withdraw() {
    // No task was created. ONLINE is still false and no reader can hold a queue.
    EVENTS.store(null_mut(), Ordering::Release);
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) fn publish() {
    ONLINE.store(true, Ordering::Release);
}

fn endpoint(slot: &AtomicPtr<c_void>) -> Option<Handle> {
    if !ONLINE.load(Ordering::Acquire) {
        return None;
    }
    Handle::new(slot.load(Ordering::Acquire))
}

pub(crate) struct Events(Handle);

impl Events {
    pub(crate) fn get() -> Option<Self> {
        endpoint(&EVENTS).map(Self)
    }

    #[cfg(any(target_arch = "xtensa", feature = "event-host"))]
    pub(crate) fn space(&self) -> u32 {
        // SAFETY: only the telemetry writer borrows this permanent queue.
        unsafe { coffee_event_space(self.0) }
    }

    #[cfg(any(target_arch = "xtensa", feature = "event-host"))]
    pub(crate) fn send(&self, event: &crate::snapshots::ShotEvent, depth: &mut u32) -> bool {
        unsafe extern "C" {
            fn coffee_event_send(
                queue: Handle,
                event: &crate::snapshots::ShotEvent,
                depth: &mut u32,
            ) -> bool;
        }
        // SAFETY: the queue takes one synchronous, by-value copy.
        unsafe { coffee_event_send(self.0, event, depth) }
    }

    #[cfg(any(
        target_arch = "xtensa",
        feature = "logs-host",
        feature = "delivery-host"
    ))]
    pub(crate) fn depth(&self) -> u32 {
        unsafe extern "C" {
            fn coffee_status_shots(queue: Handle) -> u32;
        }
        unsafe { coffee_status_shots(self.0) }
    }

    #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
    pub(super) fn read(
        &self,
        out: &mut core::mem::MaybeUninit<crate::snapshots::ShotEvent>,
        peek: bool,
    ) -> bool {
        unsafe extern "C" {
            fn coffee_storage_read(
                queue: Handle,
                out: &mut core::mem::MaybeUninit<crate::snapshots::ShotEvent>,
                peek: bool,
            ) -> bool;
        }
        // SAFETY: only the storage task reads this queue, which holds
        // complete ShotEvent records. Failure leaves out uninitialized.
        unsafe { coffee_storage_read(self.0, out, peek) }
    }
}

#[cfg(any(target_arch = "xtensa", feature = "event-host"))]
unsafe extern "C" {
    pub(crate) fn coffee_event_space(queue: Handle) -> u32;
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_install_events(queue: *mut c_void) {
    EVENTS.store(queue, Ordering::Release);
    ONLINE.store(true, Ordering::Release);
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_bound_events() -> *mut c_void {
    EVENTS.load(Ordering::Acquire)
}
