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
#[cfg(any(target_arch = "xtensa", feature = "logs-host"))]
static LOGS: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
#[cfg(any(target_arch = "xtensa", feature = "queue-host"))]
static UPDATES: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
#[cfg(any(target_arch = "xtensa", feature = "logs-host", feature = "event-host"))]
static EVENTS: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
static JOBS: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) unsafe fn bind(events: Handle, jobs: Handle, logs: Handle, updates: Handle) {
    UPDATES.store(updates.as_ptr(), Ordering::Release);
    LOGS.store(logs.as_ptr(), Ordering::Release);
    JOBS.store(jobs.as_ptr(), Ordering::Release);
    EVENTS.store(events.as_ptr(), Ordering::Release);
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) unsafe fn withdraw() {
    // No task was created. ONLINE is still false and no reader can hold a queue.
    JOBS.store(null_mut(), Ordering::Release);
    LOGS.store(null_mut(), Ordering::Release);
    UPDATES.store(null_mut(), Ordering::Release);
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

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(super) struct Jobs(Handle);

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
impl Jobs {
    pub(super) fn get() -> Option<Self> {
        endpoint(&JOBS).map(Self)
    }

    // On success the worker can retire the backing allocation before
    // this call returns. No reference into that allocation may survive.
    pub(super) unsafe fn send(&self, request: *const super::request_adapter::Request) -> bool {
        unsafe extern "C" {
            fn coffee_query_send(
                queue: Handle,
                request: *const super::request_adapter::Request,
            ) -> bool;
        }
        unsafe { coffee_query_send(self.0, request) }
    }

    // Only the storage worker may receive into its exclusive scratch slot.
    pub(super) unsafe fn receive(
        &self,
        slot: &mut core::mem::MaybeUninit<super::request_adapter::Request>,
    ) -> bool {
        unsafe extern "C" {
            fn coffee_storage_receive(
                queue: Handle,
                slot: &mut core::mem::MaybeUninit<super::request_adapter::Request>,
            ) -> bool;
        }
        unsafe { coffee_storage_receive(self.0, slot) }
    }
}

#[cfg(any(target_arch = "xtensa", feature = "logs-host"))]
pub(super) struct Logs(Handle);

#[cfg(any(target_arch = "xtensa", feature = "logs-host"))]
impl Logs {
    pub(super) fn get() -> Option<Self> {
        endpoint(&LOGS).map(Self)
    }

    pub(super) fn send(&self, request: &crate::snapshots::LogRequest) -> bool {
        unsafe extern "C" {
            fn coffee_log_send(queue: Handle, request: &crate::snapshots::LogRequest) -> bool;
        }
        // SAFETY: queue entries are complete, pointer-free LogRequest copies.
        unsafe { coffee_log_send(self.0, request) }
    }

    pub(super) fn receive(&self) -> Option<crate::snapshots::LogRequest> {
        use core::mem::MaybeUninit;
        unsafe extern "C" {
            fn coffee_log_receive(
                queue: Handle,
                out: &mut MaybeUninit<crate::snapshots::LogRequest>,
            ) -> bool;
        }
        let mut slot = MaybeUninit::uninit();
        // SAFETY: only a successful receive initialized the whole slot.
        unsafe { coffee_log_receive(self.0, &mut slot).then(|| slot.assume_init()) }
    }
}

#[cfg(any(target_arch = "xtensa", feature = "queue-host"))]
pub(crate) fn updates() -> Option<Handle> {
    endpoint(&UPDATES)
}

#[cfg(any(target_arch = "xtensa", feature = "logs-host", feature = "event-host"))]
pub(crate) struct Events(Handle);

#[cfg(any(target_arch = "xtensa", feature = "logs-host", feature = "event-host"))]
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

#[cfg(all(
    not(target_arch = "xtensa"),
    any(feature = "logs-host", feature = "event-host")
))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_install_events(queue: *mut c_void) {
    EVENTS.store(queue, Ordering::Release);
    ONLINE.store(true, Ordering::Release);
}

#[cfg(all(
    not(target_arch = "xtensa"),
    any(feature = "logs-host", feature = "event-host")
))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_bound_events() -> *mut c_void {
    EVENTS.load(Ordering::Acquire)
}

#[cfg(all(not(target_arch = "xtensa"), feature = "machine-host"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_install_jobs(queue: *mut c_void) {
    JOBS.store(queue, Ordering::Release);
    ONLINE.store(true, Ordering::Release);
}

#[cfg(all(not(target_arch = "xtensa"), feature = "machine-host"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_bound_jobs() -> *mut c_void {
    JOBS.load(Ordering::Acquire)
}

#[cfg(all(not(target_arch = "xtensa"), feature = "logs-host"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_install_logs(queue: *mut c_void) {
    LOGS.store(queue, Ordering::Release);
    ONLINE.store(true, Ordering::Release);
}

#[cfg(all(not(target_arch = "xtensa"), feature = "logs-host"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_bound_logs() -> *mut c_void {
    LOGS.load(Ordering::Acquire)
}

#[cfg(all(not(target_arch = "xtensa"), feature = "queue-host"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_install_updates(queue: *mut c_void) {
    UPDATES.store(queue, Ordering::Release);
    ONLINE.store(true, Ordering::Release);
}

#[cfg(all(not(target_arch = "xtensa"), feature = "queue-host"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_bound_updates() -> *mut c_void {
    UPDATES.load(Ordering::Acquire)
}
