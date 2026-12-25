//! Boot-only IDF bindings. The entry runs on mp_task before the VM starts.
//! Each operation installs or reuses one permanent handle.
unsafe extern "C" {
    fn coffee_uart_events() -> bool;
    fn coffee_uart_control_lock() -> bool;
    fn coffee_uart_tx_lock(port: u32) -> bool;
    fn coffee_uart_claim() -> bool;
    fn coffee_uart_release();
    fn coffee_uart_spawn() -> bool;
}

#[unsafe(no_mangle)]
extern "C" fn coffee_machine_boot() {
    if crate::transport::profile_adapter::hardware::coffee_machine_profile_load() {
        coffee_uart_boot();
    }
}

#[inline(never)]
#[unsafe(no_mangle)]
fn coffee_uart_boot() {
    super::startup::boot::start();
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
    unsafe { coffee_uart_spawn() }
}
