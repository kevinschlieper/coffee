//! Boot owns the allocation for the life of the machine. Only detached
//! batches cross into the workspace and the brew worker.
use super::{BATCH, Batch, Event, EventRing, Record};
use crate::snapshots::{RxFrame, Signals};
use core::{
    mem::MaybeUninit,
    ptr::{self, NonNull},
    sync::atomic::{AtomicPtr, Ordering},
};

static RING: AtomicPtr<EventRing> = AtomicPtr::new(ptr::null_mut());

unsafe extern "C" {
    fn coffee_slot_alloc(length: u32) -> Option<NonNull<u8>>;
    fn coffee_slot_lock(enter: bool);
}

#[cfg_attr(
    not(target_arch = "xtensa"),
    unsafe(export_name = "coffee_test_start_events")
)]
pub(crate) extern "C" fn allocate() -> bool {
    if !RING.load(Ordering::Acquire).is_null() {
        return true;
    }
    // SAFETY: startup serializes allocation, and the platform supplies
    // aligned, exclusive PSRAM. All-zero is the initial empty ring.
    unsafe {
        let Some(block) = coffee_slot_alloc(size_of::<EventRing>() as u32) else {
            return false;
        };
        let ring = block.cast::<EventRing>().as_ptr();
        ring.write_bytes(0, 1);
        RING.store(ring, Ordering::Release);
    }
    true
}

fn locked(f: impl FnOnce(&mut EventRing)) -> bool {
    let ptr = RING.load(Ordering::Acquire);
    if ptr.is_null() {
        return false;
    }
    // SAFETY: storage is never freed. The shared lock serializes all
    // readers and the telemetry writer. No borrow can leave this scope.
    unsafe {
        coffee_slot_lock(true);
        f(&mut *ptr);
        coffee_slot_lock(false);
    }
    true
}

pub(crate) unsafe fn counters_locked(input: &mut Signals) {
    // SAFETY: the observation publisher already holds the same lock.
    if let Some(ring) = unsafe { RING.load(Ordering::Acquire).as_ref() } {
        input.machine_event_sequence = ring.sequence;
        input.machine_event_lost = ring.lost;
    }
}

fn publish(event: &Event) {
    // Exhaustion also changes the loss count. Wake the owner in both cases.
    if locked(|ring| {
        ring.push(Some(event));
    }) {
        crate::wake_adapter::control();
    }
}

#[inline(never)]
#[unsafe(no_mangle)]
pub(crate) extern "C" fn coffee_machine_event_frame(
    frame: &RxFrame,
    kind: u8,
    record: Option<&Record>,
) {
    if let Some(event) = record.and_then(|r| Event::frame(frame, kind, r)) {
        publish(&event);
    }
}

#[inline(never)]
pub(crate) fn gap(lost: u32, at: u64) {
    if lost != 0 {
        publish(&Event::gap(lost, at));
    }
}

#[unsafe(no_mangle)]
pub(crate) extern "C" fn coffee_data_plane_machine_events(
    after: u32,
    limit: u8,
    batch: Option<&mut MaybeUninit<Batch>>,
) -> bool {
    let Some(batch) = batch.filter(|_| limit <= BATCH) else {
        return false;
    };
    let out = Batch::clear(batch);
    locked(|ring| {
        ring.read(after, limit, out);
    })
}
