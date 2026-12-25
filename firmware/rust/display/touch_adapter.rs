//! Synchronous RTOS and M5 operations for the single input task.
use crate::snapshots::TouchEvent;
use core::ffi::CStr;

unsafe extern "C" {
    #[link_name = "coffee_touch_ticks"]
    pub(super) safe fn ticks() -> u32;
    #[link_name = "coffee_touch_delay"]
    pub(super) safe fn delay(last: &mut u32, period_ms: u32) -> bool;
    #[link_name = "coffee_touch_pause"]
    pub(super) safe fn pause(timeout_ms: u32);
    #[link_name = "coffee_touch_sample"]
    pub(super) safe fn sample(event: &mut TouchEvent);
}

pub(super) fn milestone(stage: &'static CStr, status: &'static CStr) {
    crate::startup_adapter::worker(stage, c"touch", status, None);
}

#[unsafe(no_mangle)]
extern "C" fn coffee_touch_task(_argument: crate::Context) {
    super::touch::run();
}
