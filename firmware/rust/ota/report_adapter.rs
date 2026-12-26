//! Recovery diagnostics, retained state preparation and raw platform samples.
use core::ffi::{CStr, c_char};

unsafe extern "C" {
    fn coffee_recover_phase(phase: *const c_char) -> u32;
    fn coffee_boot_warning(phase: *const c_char, reserve: u32);
}
pub(super) fn trace(phase: &CStr) -> u32 {
    unsafe { coffee_recover_phase(phase.as_ptr()) }
}
pub(super) fn warning(phase: &CStr, reserve: u32) {
    unsafe { coffee_boot_warning(phase.as_ptr(), reserve) }
}
#[cfg(any(feature = "boot-host", target_arch = "xtensa"))]
mod boot {
    use super::*;
    unsafe extern "C" {
        #[link_name = "coffee_panic_record_prepare_boot"]
        pub(in crate::ota) safe fn prepare();
        pub(in crate::ota) safe fn nvs_flash_init() -> i32;
        #[link_name = "coffee_boot_stack_free"]
        pub(in crate::ota) safe fn stack_free() -> u32;
        #[link_name = "coffee_boot_errno"]
        pub(in crate::ota) safe fn errno() -> i32;
        #[link_name = "coffee_boot_save_error"]
        pub(in crate::ota) safe fn save_error(code: i32);
        fn coffee_boot_failure(phase: *const c_char, message: *const c_char);
    }
    pub(in crate::ota) fn terminated(message: &mut [u8; 64]) -> &CStr {
        message[63] = 0;
        // A terminator is present in-bounds and the borrow excludes mutation.
        unsafe { CStr::from_ptr(message.as_ptr().cast()) }
    }
    pub(in crate::ota) fn error(phase: &CStr, why: &CStr) {
        unsafe { coffee_boot_failure(phase.as_ptr(), why.as_ptr()) }
    }
}
#[cfg(any(feature = "boot-host", target_arch = "xtensa"))]
pub(super) use boot::*;
