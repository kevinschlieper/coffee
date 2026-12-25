//! Borrow the generated flash index and a single VM path for a synchronous
//! lookup. The result is a checked index. No VM address survives the call.
use super::release;
use core::{
    ffi::{CStr, c_char},
    slice,
};

#[repr(C)]
pub(super) struct Asset {
    path: *const c_char,
    pub(super) offset: u32,
    pub(super) length: u32,
}
impl Asset {
    pub(super) fn path(&self) -> &[u8] {
        // SAFETY: only the generated static index is admitted below.
        unsafe { CStr::from_ptr(self.path) }.to_bytes()
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_release_asset_index(
    table: *const Asset,
    count: usize,
    size: usize,
    path: *const u8,
    len: usize,
) -> usize {
    // SAFETY: the binding supplies its immutable table and complete path.
    // MicroPython string and bytes objects have storage even when empty.
    let entries = unsafe { slice::from_raw_parts(table, count) };
    let path = unsafe { slice::from_raw_parts(path, len) };
    release::find(entries, path, size).unwrap_or(usize::MAX)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_release_identity_size(
    version: bool,
    tag: *const c_char,
    value: *const c_char,
) -> usize {
    // SAFETY: both objects are generated NUL-terminated flash strings.
    let tag = unsafe { CStr::from_ptr(tag) }.to_bytes();
    let value = unsafe { CStr::from_ptr(value) }.to_bytes();
    release::identity(version, tag, value).unwrap_or(0)
}

#[unsafe(no_mangle)]
extern "C" fn coffee_release_read_size(
    size: usize,
    position: usize,
    requested: usize,
    exact: bool,
) -> usize {
    release::read(size, position, requested, exact).unwrap_or(usize::MAX)
}

#[unsafe(no_mangle)]
extern "C" fn coffee_release_seek(size: usize, position: usize, origin: i32, delta: i64) -> usize {
    release::seek(size, position, origin, delta).unwrap_or(usize::MAX)
}
