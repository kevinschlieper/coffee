//! Snapshot values cross the binding. The worker borrows the live
//! counters only while its platform holds the UART state lock.
use crate::snapshots::UartTraffic;
use core::cell::UnsafeCell;
#[cfg(not(target_arch = "xtensa"))]
use core::mem::MaybeUninit;
struct Shared(UnsafeCell<UartTraffic>);
// SAFETY: supervisor reset, both directions, and the binding all use
// the same lock. No borrowed data crosses a lock release.
unsafe impl Sync for Shared {}
static STATE: Shared = Shared(UnsafeCell::new(UartTraffic::EMPTY));

pub(super) unsafe fn locked<T>(apply: impl FnOnce(&mut UartTraffic) -> T) -> T {
    apply(unsafe { &mut *STATE.0.get() })
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_uart_traffic_snapshot_locked(out: &mut MaybeUninit<UartTraffic>) {
    unsafe { locked(|state| state.snapshot(out)) }
}

#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
pub(super) fn discarded(port: usize, bytes: u32) {
    unsafe extern "C" {
        fn coffee_uart_lock_state(enter: bool);
    }
    // SAFETY: the receive buffer was flushed outside the lock. The
    // supervisor remains the only writer during teardown.
    unsafe {
        coffee_uart_lock_state(true);
        locked(|traffic| traffic.discarded(port, bytes));
        coffee_uart_lock_state(false);
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_rx_to_tx_histogram_record(
    histogram: &mut crate::snapshots::Latency,
    start: u64,
    end: u64,
    complete: bool,
) {
    histogram.record(start, end, complete);
}
