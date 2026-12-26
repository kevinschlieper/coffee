//! Synchronous loans of the storage task's PSRAM. Between pages the
//! session holds only a reservation, never a reference into a C object.
use super::{database::Handle, fit::Calibration, sqlite_adapter::Store};
use crate::{recorder::constants::THERMAL_CLOSE, snapshots::ShotEvent};
use core::mem::MaybeUninit;
const _: () = {
    assert!(size_of::<Calibration>() <= super::fit::QUERY_BYTES);
    assert!(align_of::<Calibration>() <= align_of::<u64>());
};

// Admission and the first write use the same checked session as the
// thermal close. A second close must leave the fit in progress intact.
#[inline(never)]
pub(super) fn begin(
    db: &mut Store,
    slot: &mut MaybeUninit<Calibration>,
    event: &ShotEvent,
) -> bool {
    let Some(close) = event.thermal_sample() else {
        return false;
    };
    if close.phase != THERMAL_CLOSE || !db.reserve_fit(slot.as_mut_ptr().addr()) {
        return false;
    }
    // SAFETY: the owner supplies the exclusive query arena. Calibration
    // and its trials contain only numbers and arrays. Zero every byte
    // once before constructing the first reference.
    unsafe {
        slot.as_mut_ptr().write_bytes(0, 1);
        slot.assume_init_mut()
            .begin(&event.start, close.close_reason);
    }
    true
}

// Zero means the write committed. A negative result means deferred,
// cancelled or unavailable. Positive values are SQLite errors.
// SAFETY: the arena must remain allocated and unchanged while reserved.
#[inline(never)]
pub(super) unsafe fn next(owner: Handle, slot: &mut MaybeUninit<Calibration>) -> i32 {
    let Some(mut db) = Store::client(owner) else {
        return -1;
    };
    if db.fit_slot() != Some(slot.as_mut_ptr().addr()) {
        return -1;
    }
    // SAFETY: this is the same task and arena as begin. Competing
    // queries cannot enter until this step releases the reservation.
    unsafe { slot.assume_init_mut() }.step(&mut db)
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_db_fit_begin(
    owner: Handle,
    slot: *mut MaybeUninit<Calibration>,
    bytes: usize,
    event: &ShotEvent,
) -> bool {
    if slot.is_null() || !slot.is_aligned() || bytes < size_of::<Calibration>() {
        return false;
    }
    begin(&mut Store::attach(owner), unsafe { &mut *slot }, event)
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_db_fit_pending(owner: Handle) -> bool {
    Store::client(owner).and_then(|db| db.fit_slot()).is_some()
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_db_fit_next(owner: Handle, slot: *mut MaybeUninit<Calibration>) -> i32 {
    if slot.is_null() || !slot.is_aligned() {
        return -1;
    }
    unsafe { next(owner, &mut *slot) }
}
