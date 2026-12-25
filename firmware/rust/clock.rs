//! The workspace serializes link changes under the GIL. SNTP callbacks
//! run on the TCP/IP task and only publish clock validity and a UI wake.
#![forbid(unsafe_code)]
use crate::{clock_adapter as io, wake};
use core::sync::atomic::{
    AtomicU32,
    Ordering::{Acquire, Release},
};

const RUNNING: u32 = 1;
const SYNCHRONIZED: u32 = 2;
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

pub(super) fn connected(online: bool) -> i32 {
    if online == (STATUS.load(Acquire) & RUNNING != 0) {
        return 0;
    }
    if !online {
        io::close();
        // Losing Wi-Fi does not invalidate a previously synchronized clock.
        STATUS.fetch_and(!RUNNING, Release);
        return 0;
    }
    let error = io::open(c"pool.ntp.org");
    if error != 0 {
        return error;
    }
    let mut error = io::interval(INTERVAL_MS);
    if error == 0 {
        error = io::start();
    }
    if error != 0 {
        io::close();
        return error;
    }
    STATUS.fetch_or(RUNNING, Release);
    0
}
