//! One event group survives every session. Workers observe the same
//! start/stop level until both leases have returned. Only the supervisor
//! consumes owner notifications.
#![forbid(unsafe_code)]
use super::startup_adapter as board;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
const START: u32 = 1;
const STOP: u32 = 2;
const OWNER_STOP: u32 = 4;
const FAULT: u32 = 8;

pub(crate) fn wake_owner() {
    board::set(OWNER_STOP);
}
pub(crate) fn wake_stop(fault: bool) {
    board::set(STOP | if fault { FAULT } else { 0 });
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(super) fn reset() {
    board::clear(START | STOP | OWNER_STOP | FAULT);
}
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(super) fn commit() {
    board::set(START);
}
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(super) fn wait_owner() -> bool {
    board::wait(OWNER_STOP | FAULT, true) & FAULT != 0
}
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(in crate::transport) fn wait_start() -> bool {
    board::wait(START | STOP, false) & STOP == 0
}
