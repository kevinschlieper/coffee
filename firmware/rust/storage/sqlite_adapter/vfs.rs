//! Synchronous callbacks from the single SQLite VFS. These slots are
//! separate from the session, which is already borrowed during a statement.
use crate::storage::vfs::{CAPACITY, Files, Io, Rejection};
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
    busy: i32,
    invalid: i32,
) -> bool {
    // SAFETY: SQLite supplies the NUL-terminated name for this xOpen.
    // The driver counts at most CAPACITY bytes and never includes a NUL.
    let path = if name.is_null() || length >= CAPACITY {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(name, length) }
    };
    let files = unsafe { &mut *FILES.0.get() };
    let Err(reason) = files.claim(role, path) else {
        return true;
    };
    let (message, code) = match reason {
        Rejection::Invalid(message) => (message, invalid),
        Rejection::Busy(message) => (message, busy),
    };
    files.error.record(message, code, None);
    false
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_vfs_release(role: u8) {
    // SAFETY: the VFS calls once on open failure or when the file closes.
    unsafe { &mut *FILES.0.get() }.release(role);
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_vfs_error(
    operation: *const c_char,
    code: i32,
    role: u8,
    descriptor: i32,
    amount: i32,
    offset: i64,
) {
    // SAFETY: the C driver supplies a terminated operation name. A zero
    // role identifies a failure without an associated file descriptor.
    let operation = unsafe { core::ffi::CStr::from_ptr(operation) };
    let io = (role != 0).then_some(Io {
        descriptor,
        role,
        offset,
        amount,
    });
    unsafe { &mut *FILES.0.get() }
        .error
        .record(operation, code, io);
}

// The storage task enters and ends this scope between SQLite calls.
// No reference into it spans a statement, rollback or close.
#[inline(never)]
pub(super) fn begin() {
    unsafe { &mut *FILES.0.get() }.error.begin();
}

#[inline(never)]
pub(super) fn end() {
    unsafe { &mut *FILES.0.get() }.error.end();
}

#[inline(never)]
#[unsafe(no_mangle)]
pub(in crate::storage) unsafe extern "C" fn coffee_sqlite_vfs_copy_last_error(
    out: *mut u8,
    capacity: usize,
) -> i32 {
    if capacity == 0 || out.is_null() {
        return -1;
    }
    // SAFETY: this synchronous read is exclusive with VFS writes. A
    // caller supplies its own writable slot of the requested capacity.
    let message = unsafe { &*FILES.0.get() }.error.bytes();
    let count = message.len().min(capacity - 1);
    unsafe {
        core::ptr::copy_nonoverlapping(message.as_ptr(), out, count);
        out.add(count).write(0);
    }
    count as i32
}
