//! Synchronous callbacks from the single SQLite VFS. These slots are
//! separate from the session, which is already borrowed during a statement.
use crate::storage::vfs::{CAPACITY, Files, Rejection};
use core::{cell::UnsafeCell, ffi::c_char};

struct State(UnsafeCell<Files>);
// SAFETY: the single-threaded SQLite build runs on the storage task.
// No callback calls into SQLite or a driver while holding a slot.
unsafe impl Sync for State {}
static FILES: State = State(UnsafeCell::new(Files::EMPTY));

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_vfs_claim(
    role: u8,
    name: *const u8,
    length: usize,
    busy: &mut bool,
) -> *const c_char {
    // SAFETY: SQLite supplies the NUL-terminated name for this xOpen.
    // The driver counts at most CAPACITY bytes and never includes a NUL.
    let path = if name.is_null() || length >= CAPACITY {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(name, length) }
    };
    let files = unsafe { &mut *FILES.0.get() };
    match files.claim(role, path) {
        Ok(()) => core::ptr::null(),
        Err(reason) => {
            *busy = matches!(reason, Rejection::Busy(_));
            match reason {
                Rejection::Invalid(message) | Rejection::Busy(message) => message.as_ptr(),
            }
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_vfs_release(role: u8) {
    // SAFETY: the VFS calls once on open failure or when the file closes.
    unsafe { &mut *FILES.0.get() }.release(role);
}
