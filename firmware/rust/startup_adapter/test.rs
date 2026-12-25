//! C entry points used only by the standalone journal replay.
use super::*;

unsafe fn view<'a>(p: *const c_char) -> Option<&'a CStr> {
    (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) })
}

#[unsafe(no_mangle)]
extern "C" fn coffee_startup_diagnostics_begin() -> bool {
    startup::begin()
}
#[unsafe(no_mangle)]
extern "C" fn coffee_startup_diagnostics_started() {
    startup::started()
}
#[unsafe(no_mangle)]
extern "C" fn coffee_startup_diagnostics_flush() {
    startup::flush()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_startup_diagnostics_checkpoint(
    name: *const c_char,
    task: *const c_char,
    status: *const c_char,
    error: *const c_char,
) {
    unsafe {
        startup::checkpoint(
            view(name).unwrap_or(c""),
            view(task).unwrap_or(c""),
            view(status).unwrap_or(c""),
            view(error),
        )
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_startup_diagnostics_worker(
    name: *const c_char,
    task: *const c_char,
    status: *const c_char,
    error: *const c_char,
) {
    // SAFETY: the C test fixture calls this entry with string literals only.
    unsafe {
        if let Some(name) = view(name) {
            startup::worker(
                name,
                view(task).unwrap_or(c""),
                view(status).unwrap_or(c""),
                view(error),
            );
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_startup_diagnostics_fail(
    name: *const c_char,
    task: *const c_char,
    error: *const c_char,
) {
    unsafe {
        startup::fail(
            view(name).unwrap_or(c""),
            view(task).unwrap_or(c""),
            view(error),
        )
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_startup_diagnostics_test_reset_runtime() {
    // SAFETY: the single-threaded journal replay simulates a power cycle.
    unsafe {
        STATE.0.get().write(Writer::EMPTY);
    }
    MUTEX.store(ptr::null_mut(), Ordering::Relaxed);
    CREATING.store(false, Ordering::Relaxed);
    NEXT.store(0, Ordering::Relaxed);
    for slot in &SLOTS {
        slot.ready.store(false, Ordering::Relaxed);
    }
}
