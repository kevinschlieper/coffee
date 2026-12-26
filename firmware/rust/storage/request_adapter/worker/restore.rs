//! The single storage worker supplies its permanent status record,
//! absolute filename and one aligned query slot, all outside the VM.
use super::{Scratch, Slot};
use crate::storage::{database::Handle, restore::Startup, sqlite_adapter::Store};
use core::{ffi::CStr, mem::MaybeUninit};

unsafe extern "C" {
    #[link_name = "coffee_storage_directory"]
    pub(in crate::storage) safe fn directory() -> i32;
}

pub(in crate::storage) fn terminated(out: &[u8; 64]) -> &CStr {
    if out[63] != 0 {
        return c"storage error";
    }
    // SAFETY: the last byte terminates the bounded message.
    unsafe { CStr::from_ptr(out.as_ptr().cast()) }
}
pub(in crate::storage) fn checkpoint(
    stage: &'static CStr,
    status: &'static CStr,
    error: Option<&CStr>,
) {
    crate::startup::checkpoint(stage, c"storage", status, error);
}

#[inline(never)]
pub(in crate::storage) fn start(
    owner: Handle,
    slot: &mut MaybeUninit<Slot>,
    retry: &mut u64,
    path: &CStr,
    initial: bool,
) -> bool {
    Startup { initial }.start(&mut Store::attach(owner), path, retry, &mut Scratch(slot))
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_db_start(
    owner: Handle,
    slot: *mut MaybeUninit<Slot>,
    retry: &mut u64,
    path: *const core::ffi::c_char,
    initial: bool,
) -> bool {
    if owner.is_none() || slot.is_null() || !slot.is_aligned() || path.is_null() {
        return false;
    }
    unsafe { start(owner, &mut *slot, retry, CStr::from_ptr(path), initial) }
}
