//! Synchronous C access for individual request witnesses. Only a
//! caller that already holds the control lock may borrow a slot.
use super::{
    MaybeUninit, RequestLedger, RequestReceipt,
    ledger::{Entry, Failure},
    name,
};
use core::ptr::null_mut;
const NEW: i32 = 0;
const DUPLICATE: i32 = 1;
const CONFLICT: i32 = Failure::Conflict as i32;

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_request_ledger_reset(
    ledger: Option<&mut MaybeUninit<RequestLedger>>,
    session: *const u8,
) -> bool {
    let Some(ledger) = ledger else {
        return false;
    };
    if session.is_null() {
        return false;
    }
    let Some(n) = (0..64).find(|&i| unsafe { *session.add(i) == 0 }) else {
        return false;
    };
    if n == 0 {
        return false;
    }
    // The zero value means an unused receipt and an empty ledger.
    unsafe {
        ledger.as_mut_ptr().write_bytes(0, 1);
        let id = &mut ledger.assume_init_mut().session_id;
        id.as_mut_ptr().copy_from_nonoverlapping(session, n);
    }
    true
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_request_find(
    ledger: Option<&mut RequestLedger>,
    session: *const u8,
    id: u32,
) -> *mut RequestReceipt {
    let Some(ledger) = ledger else {
        return null_mut();
    };
    if id == 0 || !unsafe { name(&session, 64) }.is_some_and(|s| ledger.matches(s)) {
        return null_mut();
    }
    ledger.find(id).map_or(null_mut(), core::ptr::from_mut)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_request_begin(
    ledger: Option<&mut RequestLedger>,
    session: *const u8,
    operation: u8,
    id: u32,
    fingerprint: Option<&[u8; 32]>,
    out: Option<&mut MaybeUninit<*mut RequestReceipt>>,
) -> i32 {
    let Some(out) = out else {
        return CONFLICT;
    };
    let out = out.write(null_mut());
    let (Some(ledger), Some(fingerprint)) = (ledger, fingerprint) else {
        return CONFLICT;
    };
    if id == 0 {
        return CONFLICT;
    }
    let Some(session) = (unsafe { name(&session, 64) }) else {
        return Failure::Session as i32;
    };
    match ledger.begin(session, operation, id, fingerprint) {
        Ok(Entry::New(r)) => {
            *out = r;
            NEW
        }
        Ok(Entry::Duplicate(r)) => {
            *out = r;
            DUPLICATE
        }
        Err(e) => e as i32,
    }
}
