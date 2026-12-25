//! Only finite calls carrying native work cross this fence. The
//! interpreter owns the GIL when it begins teardown, so the count can
//! only decrease until every outstanding reply is safe to retire.
#![forbid(unsafe_code)]
use crate::vm_adapter as io;
use core::sync::atomic::{
    AtomicU32,
    Ordering::{AcqRel, Acquire, Release},
};

static CALLS: AtomicU32 = AtomicU32::new(0);
const OWNER_TIMEOUT_US: u64 = 8_000_000;

pub(super) fn begin() {
    CALLS.fetch_add(1, AcqRel);
}

pub(super) fn complete() {
    // Decrement *before* attempting to reacquire the interpreter.
    CALLS.fetch_sub(1, Release);
}

pub(super) fn pending() -> u32 {
    CALLS.load(Acquire)
}

pub(super) fn quiesce() -> bool {
    if pending() == 0 {
        return true;
    }
    let started = io::clock();
    while pending() != 0 {
        if io::clock().wrapping_sub(started) >= OWNER_TIMEOUT_US {
            return false;
        }
        io::wait_tick();
    }
    true
}
