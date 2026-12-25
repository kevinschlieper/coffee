//! Synchronous RTOS and M5 operations for the single input task.
use crate::snapshots::TouchEvent;
use core::ffi::{CStr, c_char};

unsafe extern "C" {
    #[link_name = "coffee_touch_ticks"]
    pub(super) safe fn ticks() -> u32;
    #[link_name = "coffee_touch_delay"]
    pub(super) safe fn delay(last: &mut u32, period_ms: u32) -> bool;
    #[link_name = "coffee_touch_pause"]
    pub(super) safe fn pause(timeout_ms: u32);
    #[link_name = "coffee_touch_sample"]
    pub(super) safe fn sample(event: &mut TouchEvent);
    fn coffee_startup_diagnostics_worker(
        stage: *const c_char,
        task: *const c_char,
        status: *const c_char,
        error: *const c_char,
    );
}

pub(super) fn milestone(stage: &CStr, status: &CStr) {
    // SAFETY: diagnostics copy each string during this call.
    unsafe {
        coffee_startup_diagnostics_worker(
            stage.as_ptr(),
            c"touch".as_ptr(),
            status.as_ptr(),
            core::ptr::null(),
        )
    }
}

#[unsafe(no_mangle)]
extern "C" fn coffee_touch_task(_argument: crate::Context) {
    super::touch::run();
}
