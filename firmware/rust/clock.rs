//! The workspace serializes link changes under the GIL. SNTP callbacks
//! run on the TCP/IP task and only publish clock validity and a UI wake.
#![forbid(unsafe_code)]
use crate::{clock_adapter as driver, wake};
use core::sync::atomic::{
    AtomicU32,
    Ordering::{Acquire, Release},
};

const RUNNING: u32 = 1;
const SYNCHRONIZED: u32 = 2;
const SERVER: &core::ffi::CStr = c"pool.ntp.org";
const INTERVAL_MS: u32 = 24 * 60 * 60 * 1000;
static STATUS: AtomicU32 = AtomicU32::new(0);

pub(super) fn status() -> u8 {
    STATUS.load(Acquire) as u8
}

pub(super) fn synchronized() {
    STATUS.fetch_or(SYNCHRONIZED, Release);
    // Standby can be waiting for a valid date before loading statistics.
    wake::ui();
}

// A successful open must either reach Running or be released. The
// infallible close preserves the original error for the workspace.
pub(super) fn set_connected(online: bool) -> i32 {
    if online == (STATUS.load(Acquire) & RUNNING != 0) {
        return 0;
    }
    if !online {
        driver::close();
        // Wi-Fi loss does not invalidate a previously synchronized clock.
        STATUS.fetch_and(!RUNNING, Release);
        return 0;
    }
    let opened = driver::open(SERVER);
    if opened != 0 {
        return opened;
    }
    let mut result = driver::interval(INTERVAL_MS);
    if result == 0 {
        result = driver::start();
    }
    if result == 0 {
        STATUS.fetch_or(RUNNING, Release);
    } else {
        driver::close();
    }
    result
}
