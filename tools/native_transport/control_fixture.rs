//! Isolated host traces can supply their own PSRAM and inspect the
//! ledger between calls. The complete machine replay allocates at boot.
use super::*;

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_control_install(core: *mut Core, mutex: *mut core::ffi::c_void) {
    MUTEX.store(mutex, Ordering::Release);
    CORE.store(core, Ordering::Release);
}

// The caller must stop the workers before inspecting or seeding a trace.
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_control_ledger(core: *mut Core) -> *mut RequestLedger {
    if core.is_null() || CORE.load(Ordering::Acquire) != core {
        return null_mut();
    }
    LEDGER.0.get()
}
