//! One synchronous loan from the storage task. Neither the event,
//! detached loss nor any reference into the query arena can escape.
use super::{database::Handle, fit::Calibration, fit_adapter, sqlite_adapter::Store};
use crate::{
    pump::state::Access,
    recorder::queue_adapter as queue,
    snapshots::{ShotEvent, ShotLoss},
};
use core::mem::MaybeUninit;
pub(super) use queue::{acknowledge, history};

unsafe extern "C" {
    safe fn coffee_record_clock() -> u64;
}

pub(super) fn now() -> u64 {
    coffee_record_clock()
}

pub(super) fn dropped() {
    let mut access = Access::enter();
    crate::inbox_adapter::admission(&mut access, false, 0);
}

pub(super) fn lost(event: &ShotEvent) {
    queue::latch(event, false);
}

pub(super) struct Delivery<'a> {
    pub(super) store: Store,
    pub(super) retry: &'a mut u64,
    slot: &'a mut MaybeUninit<Calibration>,
}

impl Delivery<'_> {
    pub(super) fn capture_error(&self, code: i32) {
        super::failures::database(&self.store, code)
    }

    pub(super) fn fit(&mut self, event: &ShotEvent) -> bool {
        fit_adapter::begin(&mut self.store, self.slot, event)
    }
}

// The event and detached loss use disjoint PSRAM slots. A turn
// without an event recovers a loss after the queue has drained.
#[inline(never)]
pub(super) fn deliver(
    owner: Handle,
    slot: &mut MaybeUninit<Calibration>,
    retry: &mut u64,
    event: Option<&ShotEvent>,
    out: &mut MaybeUninit<ShotLoss>,
) -> bool {
    let Some(store) = Store::client(owner) else {
        return false;
    };
    let mut delivery = Delivery { store, retry, slot };
    let loss = queue::snapshot(out);
    match event {
        Some(event) => delivery.event(event, loss),
        None => loss.is_some_and(|snapshot| delivery.recover(snapshot)),
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_storage_deliver(
    owner: Handle,
    slot: &mut MaybeUninit<Calibration>,
    retry: &mut u64,
    event: Option<&ShotEvent>,
    out: &mut MaybeUninit<ShotLoss>,
) -> bool {
    deliver(owner, slot, retry, event, out)
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
#[inline(never)]
pub(super) fn take(owner: Handle, out: &mut MaybeUninit<ShotEvent>, waiting: &mut bool) -> bool {
    let Some(queue) = super::ports_adapter::Events::get() else {
        return false;
    };
    let Some(store) = Store::client(owner) else {
        return false;
    };
    if store.fit_slot().is_some() {
        // SAFETY: FreeRTOS copies the entire tagged event on success.
        if !queue.read(out, true) {
            return false;
        }
        if super::delivery::defer(unsafe { out.assume_init_ref() }) {
            *waiting = true;
            return false;
        }
    }
    queue.read(out, false)
}
