//! Boot-only IDF bindings. The entry runs on mp_task before the VM starts.
//! Each operation installs or reuses one permanent handle.
use core::{
    ffi::c_void,
    ptr::null_mut,
    sync::atomic::{AtomicPtr, Ordering},
};

// The VM starts after boot returns. A preempting owner may use the parked
// pair immediately, but the client cannot notify a failed launch.
static SUPERVISOR: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

unsafe extern "C" {
    fn coffee_uart_events() -> bool;
    fn coffee_uart_control_lock() -> bool;
    fn coffee_uart_tx_lock(port: u32) -> bool;
    fn coffee_uart_claim() -> bool;
    fn coffee_uart_release();
    fn coffee_uart_spawn() -> *mut c_void;
    fn coffee_workspace_wake_retry(task: *mut c_void);
}

#[unsafe(no_mangle)]
extern "C" fn coffee_uart_boot() {
    if crate::transport::profile_adapter::hardware::ready() {
        super::startup::boot::start();
    }
}

pub(super) fn core_storage() -> bool {
    crate::control::storage_adapter::allocate()
}
pub(super) fn events() -> bool {
    unsafe { coffee_uart_events() }
}
pub(super) fn control_lock() -> bool {
    unsafe { coffee_uart_control_lock() }
}
pub(super) fn tx_lock(port: u32) -> bool {
    unsafe { coffee_uart_tx_lock(port) }
}
pub(super) fn claim() -> bool {
    unsafe { coffee_uart_claim() }
}
pub(super) fn release() {
    unsafe { coffee_uart_release() }
}
pub(super) fn spawn() -> bool {
    let task = unsafe { coffee_uart_spawn() };
    if task.is_null() {
        return false;
    }
    SUPERVISOR.store(task, Ordering::Release);
    true
}

#[inline(never)]
pub(crate) fn booted() -> bool {
    !SUPERVISOR.load(Ordering::Acquire).is_null()
}

pub(crate) fn wake_retry() {
    let task = SUPERVISOR.load(Ordering::Acquire);
    if !task.is_null() {
        // SAFETY: the installed task is permanent across client restarts.
        unsafe { coffee_workspace_wake_retry(task) };
    }
}
