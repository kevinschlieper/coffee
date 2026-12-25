//! PSRAM, NVS and the capture critical section. Nothing in this adapter
//! lends the diagnostic ring to a C caller.
use super::{
    Record,
    history::{self, Error, History, Ring},
};
use core::{cell::UnsafeCell, mem, ptr::NonNull};

// All fields are integers. The writer fills a complete record in one
// worker-local slot before publishing the two detached copies.
pub(super) const EMPTY_RECORD: Record = unsafe { mem::zeroed() };

unsafe extern "C" {
    fn coffee_history_lock(enter: bool);
    fn coffee_history_allocate(size: usize) -> *mut Ring;
    fn coffee_history_free(ring: NonNull<Ring>);
}

struct Shared(UnsafeCell<History>);
// SAFETY: every access holds the same capture lock, independent of the
// VM and data-plane locks. No reference survives the closure.
unsafe impl Sync for Shared {}
static STATE: Shared = Shared(UnsafeCell::new(History::EMPTY));

#[inline(always)]
pub(super) fn locked<T>(f: impl FnOnce(&mut History) -> T) -> T {
    unsafe { coffee_history_lock(true) };
    let value = f(unsafe { &mut *STATE.0.get() });
    unsafe { coffee_history_lock(false) };
    value
}

pub(super) struct Block(NonNull<Ring>);
impl Drop for Block {
    fn drop(&mut self) {
        unsafe { coffee_history_free(self.0) };
    }
}

impl Block {
    pub(super) fn install(self) -> &'static mut Ring {
        let mut ptr = self.0;
        mem::forget(self);
        // SAFETY: the unique, aligned allocation was zeroed by the port.
        // Every field is an integer. It is retained for the whole boot.
        unsafe { ptr.as_mut() }
    }
}

pub(super) fn allocate() -> Option<Block> {
    NonNull::new(unsafe { coffee_history_allocate(size_of::<Ring>()) }).map(Block)
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_uart_capture_cutoff() -> u32 {
    history::cutoff()
}

#[unsafe(no_mangle)]
extern "C" fn coffee_uart_storage_queue_snapshot(
    depth: Option<&mut u32>,
    high: Option<&mut u32>,
    dropped: Option<&mut u32>,
) {
    let (count, peak, lost) = history::snapshot();
    if let Some(depth) = depth {
        *depth = count;
    }
    if let Some(high) = high {
        *high = peak;
    }
    if let Some(dropped) = dropped {
        *dropped = lost;
    }
}

#[inline(never)]
#[unsafe(no_mangle)]
pub(in crate::transport) extern "C" fn coffee_history_restore() {
    history::restore();
}

#[unsafe(no_mangle)]
extern "C" fn coffee_history_settings(error: &mut i32) -> bool {
    history::restore();
    let (enabled, status) = history::settings();
    *error = status;
    enabled
}

#[unsafe(no_mangle)]
extern "C" fn coffee_history_set(enabled: bool, error: &mut i32) -> bool {
    history::restore();
    *error = match history::configure(enabled) {
        Ok(()) => 0,
        Err(Error::Allocation) => return false,
        Err(Error::Persistence(code)) => code,
    };
    true
}

// Narrow history witnesses supply a completed transfer directly.
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_uart_record(
    direction: u32,
    origin: u8,
    bytes: *const u8,
    len: usize,
    enqueued: usize,
    rx_us: u64,
    tx_us: u64,
    wait_us: u64,
    wait_measured: bool,
    enqueue_measured: bool,
    flags: u8,
) {
    if len > EMPTY_RECORD.bytes.len() || bytes.is_null() {
        return;
    }
    let mut tx = crate::transport::worker_adapter::Metrics::new(0, rx_us, origin, len);
    tx.flags = flags;
    tx.count = enqueued;
    tx.end_us = tx_us;
    tx.wait_us = wait_us;
    tx.measured = wait_measured;
    tx.enqueued = enqueue_measured;
    // SAFETY: the witness lends a single chunk for this call.
    history::raw(direction as u8, &tx, unsafe {
        core::slice::from_raw_parts(bytes, len)
    });
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_uart_record_control(
    event: &crate::control::Event,
    enqueued: usize,
    tx_us: u64,
    flags: u8,
) {
    history::control(event, enqueued, tx_us, flags);
}
