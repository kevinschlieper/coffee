//! The startup writer defers I/O until a checkpoint. Only strings with
//! a machine lifetime may cross this deferred handoff.
use core::ffi::{CStr, c_char};

pub(crate) fn worker(
    stage: &'static CStr,
    task: &'static CStr,
    status: &'static CStr,
    error: Option<&'static CStr>,
) {
    unsafe extern "C" {
        fn coffee_startup_diagnostics_worker(
            stage: *const c_char,
            task: *const c_char,
            status: *const c_char,
            error: *const c_char,
        );
    }
    // SAFETY: all four strings remain valid after this worker exits.
    unsafe {
        coffee_startup_diagnostics_worker(
            stage.as_ptr(),
            task.as_ptr(),
            status.as_ptr(),
            error.map_or(core::ptr::null(), CStr::as_ptr),
        )
    }
}
