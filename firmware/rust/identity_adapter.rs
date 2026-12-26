//! The binding and the brew guard use the same data-plane lock.
//! C strings are borrowed for one call. Only fixed-size copies persist.
use crate::identity::Identity;
use core::{
    cell::UnsafeCell,
    ffi::{CStr, c_char},
};

struct Shared(UnsafeCell<Identity>);
// SAFETY: all mutations require the data-plane lock. Reads occur under
// that lock and cannot escape except as a copy or a loan from Access.
unsafe impl Sync for Shared {}
static STATE: Shared = Shared(UnsafeCell::new(Identity::EMPTY));

#[cfg(any(target_arch = "xtensa", feature = "record-host", feature = "pump-host"))]
pub(crate) fn for_brew(_guard: &crate::pump::state::Access) -> &Identity {
    unsafe { &*STATE.0.get() }
}

#[cfg(any(target_arch = "xtensa", feature = "logs-host"))]
pub(crate) unsafe fn with_locked<T>(read: impl FnOnce(&Identity) -> T) -> T {
    read(unsafe { &*STATE.0.get() })
}

// SAFETY: caller provides either a null pointer or a terminated string
// valid for the duration of this synchronous binding.
pub(crate) unsafe fn bytes(input: &*const c_char) -> &[u8] {
    let ptr = *input;
    if ptr.is_null() {
        &[]
    } else {
        unsafe { CStr::from_ptr(ptr) }.to_bytes()
    }
}

// SAFETY: the caller holds the machine lock with no outstanding
// identity or learning loans. The three publications are disjoint.
pub(crate) unsafe fn bind_locked(pump: &mut crate::pump::state::Owner, input: [&[u8]; 4]) -> bool {
    unsafe {
        crate::storage::with_corrections_locked(|learning| {
            (&mut *STATE.0.get()).bind(pump, learning, input)
        })
    }
}

#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
#[inline(never)]
pub(crate) fn bind(input: [&[u8]; 4]) {
    let notify = crate::pump::state::Access::enter().bind_identity(input);
    if notify {
        crate::pump::state::notify_worker();
    }
}

#[cfg(all(not(target_arch = "xtensa"), feature = "workspace-host"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_data_plane_set_identity(
    runtime: *const c_char,
    profile: *const c_char,
    firmware: *const c_char,
    transport: *const c_char,
) {
    bind(unsafe {
        [
            bytes(&runtime),
            bytes(&profile),
            bytes(&firmware),
            bytes(&transport),
        ]
    });
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_identity_bind_locked(
    runtime: *const c_char,
    profile: *const c_char,
    firmware: *const c_char,
    transport: *const c_char,
) -> bool {
    unsafe {
        let input = [
            bytes(&runtime),
            bytes(&profile),
            bytes(&firmware),
            bytes(&transport),
        ];
        crate::machine_adapter::locked(|state| bind_locked(&mut state.pump, input))
    }
}

// SAFETY: the caller holds the machine lock with no other identity loan.
// Decode the VM's detached C string before entering this critical section.
pub(crate) unsafe fn matches_locked(expected: &[u8]) -> bool {
    unsafe { (&*STATE.0.get()).matches(expected) }
}

pub(crate) unsafe fn request_locked(expected: &[u8], seconds: u8, now: u64, started: bool) -> bool {
    unsafe {
        (&mut *STATE.0.get()).request(
            expected,
            seconds,
            now,
            started,
            crate::display::panel_ready(),
        )
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_identity_matches_locked(expected: *const c_char) -> bool {
    unsafe { matches_locked(bytes(&expected)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_wake_request_locked(
    expected: *const c_char,
    seconds: u8,
    now: u64,
    started: bool,
) -> bool {
    unsafe { request_locked(bytes(&expected), seconds, now, started) }
}

pub(crate) unsafe fn take_locked() -> Option<u64> {
    unsafe { &mut *STATE.0.get() }.take()
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_wake_take_locked(out: &mut u64) -> bool {
    let wake = unsafe { take_locked() };
    *out = wake.unwrap_or(0);
    wake.is_some()
}
