//! NVS handle owned by a single checkpoint. Reads distinguish a missing
//! key from a damaged record or a change between sizing and copying.
use core::{
    ffi::{CStr, c_char, c_void},
    ptr,
};
unsafe extern "C" {
    fn coffee_diagnostic_open(name: *const c_char, handle: &mut u32) -> i32;
    safe fn coffee_diagnostic_missing(code: i32) -> bool;
    fn nvs_get_u32(handle: u32, key: *const c_char, value: &mut u32) -> i32;
    fn nvs_set_u32(handle: u32, key: *const c_char, value: u32) -> i32;
    fn nvs_get_blob(handle: u32, key: *const c_char, value: *mut c_void, len: &mut usize) -> i32;
    fn nvs_set_blob(handle: u32, key: *const c_char, value: *const c_void, len: usize) -> i32;
    fn nvs_commit(handle: u32) -> i32;
    fn nvs_close(handle: u32);
}
fn check(rc: i32) -> Result<(), i32> {
    if rc == 0 { Ok(()) } else { Err(rc) }
}
pub(crate) struct Journal(u32);

impl Journal {
    pub(crate) fn open(name: &CStr) -> Result<Self, i32> {
        let mut handle = 0;
        check(unsafe { coffee_diagnostic_open(name.as_ptr(), &mut handle) })?;
        Ok(Self(handle))
    }

    pub(crate) fn sequence(&self) -> Result<Option<u32>, i32> {
        let mut seq = 0;
        let rc = unsafe { nvs_get_u32(self.0, c"sequence".as_ptr(), &mut seq) };
        if coffee_diagnostic_missing(rc) {
            return Ok(None);
        }
        check(rc)?;
        Ok(Some(seq))
    }

    pub(crate) fn current<'a>(&self, bytes: &'a mut [u8]) -> Result<Option<&'a [u8]>, ()> {
        let mut len = 0;
        let key = c"current".as_ptr();
        let rc = unsafe { nvs_get_blob(self.0, key, ptr::null_mut(), &mut len) };
        if coffee_diagnostic_missing(rc) {
            return Ok(None);
        }
        if rc != 0 || len >= bytes.len() {
            return Err(());
        }
        let dst = bytes.get_mut(..len).ok_or(())?;
        // SAFETY: pass the actual capacity, then check the returned length.
        check(unsafe { nvs_get_blob(self.0, key, dst.as_mut_ptr().cast(), &mut len) })
            .map_err(|_| ())?;
        if len != dst.len() {
            return Err(());
        }
        Ok(Some(dst))
    }

    pub(crate) fn put(&mut self, key: &CStr, bytes: &[u8]) -> Result<(), i32> {
        check(unsafe { nvs_set_blob(self.0, key.as_ptr(), bytes.as_ptr().cast(), bytes.len()) })
    }
    pub(crate) fn write_sequence(&mut self, value: u32) -> Result<(), i32> {
        check(unsafe { nvs_set_u32(self.0, c"sequence".as_ptr(), value) })
    }
    pub(crate) fn commit(&mut self) -> Result<(), i32> {
        check(unsafe { nvs_commit(self.0) })
    }
}
impl Drop for Journal {
    fn drop(&mut self) {
        // SAFETY: only open constructs this non-Copy handle.
        unsafe { nvs_close(self.0) };
    }
}
