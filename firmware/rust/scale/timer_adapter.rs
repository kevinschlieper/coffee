//! ABI names for the linked telemetry entry and the VM's display strings.
use super::timer;
use core::ffi::c_char;

#[cfg(not(target_arch = "xtensa"))]
mod host;

#[cfg(any(
    target_arch = "xtensa",
    feature = "scale-host",
    feature = "timer-probe-host"
))]
#[unsafe(no_mangle)]
pub(crate) extern "C" fn coffee_cycle_timer(
    observer: &mut timer::Observer,
    cycle: &crate::snapshots::Cycle,
    live: &crate::snapshots::Live,
    drive: &crate::snapshots::DriveTelemetry,
    at: u64,
) {
    let mut event = timer::Event::EMPTY;
    if !timer::observe(observer, cycle, live, drive, at, &mut event) {
        return;
    }
    #[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
    super::client::timer_event(
        &event,
        super::manager::SETUP_TIMEOUT_US,
        super::manager::INVALID_STATE,
    );
    #[cfg(not(any(target_arch = "xtensa", feature = "scale-host")))]
    {
        unsafe extern "C" {
            safe fn coffee_test_timer_submit(event: &timer::Event);
        }
        coffee_test_timer_submit(&event);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_state_name(state: u8) -> *const c_char {
    timer::state_name(state).as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_command_state_name(state: u8) -> *const c_char {
    timer::command_state_name(state).as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_command_name(cmd: u8) -> *const c_char {
    timer::command_name(cmd).as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_reason_name(reason: u8) -> *const c_char {
    timer::reason_name(reason).as_ptr()
}
