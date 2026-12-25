//! The SDK driver starts with Done and echoes the returned operation
//! on its next call. The single link change is serialized by the GIL.
//! Nothing on its stack is borrowed after a call returns.
use super::clock::{self, Action};

#[unsafe(no_mangle)]
extern "C" fn coffee_clock_next(
    online: bool,
    completed: Action,
    result: i32,
    server: &mut *const core::ffi::c_char,
    interval_ms: &mut u32,
) -> Action {
    *server = clock::SERVER.as_ptr();
    *interval_ms = clock::INTERVAL_MS;
    clock::next(online, completed, result)
}

#[unsafe(no_mangle)]
extern "C" fn coffee_clock_synchronized() {
    crate::clock::synchronized();
}

#[unsafe(no_mangle)]
extern "C" fn coffee_clock_sync_status() -> u8 {
    crate::clock::status()
}
