//! One stack-local request per synchronous connection change. Only Rust
//! sets the action after the C driver's initial zero (Done). ESP-IDF
//! retains the static server string until deinitialization.
use super::clock::{self, Action};

#[repr(C)]
struct Transfer {
    action: Action,
    interval_ms: u32,
    server: *const core::ffi::c_char,
}

#[unsafe(no_mangle)]
extern "C" fn coffee_clock_next(online: bool, result: i32, transfer: &mut Transfer) {
    transfer.action = clock::next(online, transfer.action, result);
    transfer.interval_ms = clock::INTERVAL_MS;
    transfer.server = clock::SERVER.as_ptr();
}

#[unsafe(no_mangle)]
extern "C" fn coffee_clock_synchronized() {
    crate::clock::synchronized();
}

#[unsafe(no_mangle)]
extern "C" fn coffee_clock_sync_status() -> u8 {
    crate::clock::status()
}
