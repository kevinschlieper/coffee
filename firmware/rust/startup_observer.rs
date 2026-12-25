//! Narrow host witnesses intercept synchronous checkpoints and worker
//! publications. The journal replay links the real writer and NVS adapter.
use core::ffi::{CStr, c_char};

pub(crate) fn worker(
    name: &'static CStr,
    task: &'static CStr,
    status: &'static CStr,
    error: Option<&'static CStr>,
) {
    unsafe extern "C" {
        fn coffee_startup_diagnostics_worker(
            name: *const c_char,
            task: *const c_char,
            status: *const c_char,
            error: *const c_char,
        );
    }
    unsafe {
        coffee_startup_diagnostics_worker(
            name.as_ptr(),
            task.as_ptr(),
            status.as_ptr(),
            error.map_or(core::ptr::null(), CStr::as_ptr),
        )
    }
}

#[cfg(feature = "machine-host")]
pub(crate) use observer::*;

#[cfg(feature = "machine-host")]
mod observer {
    use super::*;
    unsafe extern "C" {
        #[link_name = "coffee_startup_diagnostics_begin"]
        pub(crate) safe fn begin() -> bool;
        #[link_name = "coffee_startup_diagnostics_started"]
        pub(crate) safe fn started();
        #[link_name = "coffee_startup_diagnostics_flush"]
        pub(crate) safe fn flush();
        fn coffee_startup_diagnostics_checkpoint(
            name: *const c_char,
            task: *const c_char,
            status: *const c_char,
            error: *const c_char,
        );
        fn coffee_startup_diagnostics_fail(
            name: *const c_char,
            task: *const c_char,
            error: *const c_char,
        );
    }
    pub(crate) fn checkpoint(name: &CStr, task: &CStr, status: &CStr, error: Option<&CStr>) {
        unsafe {
            coffee_startup_diagnostics_checkpoint(
                name.as_ptr(),
                task.as_ptr(),
                status.as_ptr(),
                error.map_or(core::ptr::null(), CStr::as_ptr),
            )
        }
    }
    pub(crate) fn fail(name: &CStr, task: &CStr, error: Option<&CStr>) {
        unsafe {
            coffee_startup_diagnostics_fail(
                name.as_ptr(),
                task.as_ptr(),
                error.map_or(core::ptr::null(), CStr::as_ptr),
            )
        }
    }
}
