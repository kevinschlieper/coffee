//! The workspace serializes link changes under the GIL. SNTP callbacks
//! run on the TCP/IP task and only publish clock validity and a UI wake.
#![forbid(unsafe_code)]
use crate::wake;
use core::sync::atomic::{
    AtomicU32,
    Ordering::{Acquire, Release},
};

const RUNNING: u32 = 1;
const SYNCHRONIZED: u32 = 2;
pub(super) const SERVER: &core::ffi::CStr = c"pool.ntp.org";
pub(super) const INTERVAL_MS: u32 = 24 * 60 * 60 * 1000;
static STATUS: AtomicU32 = AtomicU32::new(0);

pub(super) fn status() -> u8 {
    STATUS.load(Acquire) as u8
}

pub(super) fn synchronized() {
    STATUS.fetch_or(SYNCHRONIZED, Release);
    // Standby can be waiting for a valid date before loading statistics.
    wake::ui();
}

#[repr(u8)]
#[derive(Clone, Copy)]
pub(super) enum Action {
    Done,
    Open,
    Interval,
    Start,
    Close,
}

// A single, synchronous exchange with the SDK driver. Close is infallible
// and leaves the original failure available to the workspace.
pub(super) fn next(online: bool, completed: Action, result: i32) -> Action {
    use Action::*;
    match completed {
        Done if online == (STATUS.load(Acquire) & RUNNING != 0) => Done,
        Done if online => Open,
        Done => Close,
        Open if result != 0 => Done,
        Open => Interval,
        Interval | Start if result != 0 => Close,
        Interval => Start,
        Start => {
            STATUS.fetch_or(RUNNING, Release);
            Done
        }
        Close => {
            // Losing Wi-Fi does not invalidate a previously synchronized clock.
            STATUS.fetch_and(!RUNNING, Release);
            Done
        }
    }
}
