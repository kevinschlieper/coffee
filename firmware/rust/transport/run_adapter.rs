//! The binding and both workers already hold the UART state lock.
//! Read a scalar and release the loan before entering any driver.
use super::{run::Run, traffic_adapter};
use core::cell::UnsafeCell;
struct Shared(UnsafeCell<Run>);
// SAFETY: the same lock covers the run, traffic and client slots.
// No reference escapes or crosses a call out of the owner.
unsafe impl Sync for Shared {}
static STATE: Shared = Shared(UnsafeCell::new(Run::EMPTY));

pub(crate) unsafe fn locked<T>(f: impl FnOnce(&mut Run) -> T) -> T {
    f(unsafe { &mut *STATE.0.get() })
}

#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
#[inline(never)]
pub(super) fn publish(view: &super::lifecycle::Lifecycle) {
    unsafe extern "C" {
        fn coffee_uart_lock_state(enter: bool);
    }
    // SAFETY: the single supervisor publishes only between driver calls.
    unsafe {
        coffee_uart_lock_state(true);
        locked(|run| run.publish(view));
        coffee_uart_lock_state(false);
    }
}

// The live view only needs the lifecycle and availability. A full query
// also detaches the identity, counters and queue depths at the same instant.
#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_client_snapshot(
    lifecycle: &mut core::mem::MaybeUninit<super::lifecycle::Lifecycle>,
    traffic: Option<&mut core::mem::MaybeUninit<crate::snapshots::UartTraffic>>,
    pending: Option<&mut core::mem::MaybeUninit<[u8; 2]>>,
    identity: Option<&mut core::mem::MaybeUninit<crate::client::Id>>,
) -> bool {
    crate::client_adapter::workspace::with_run(|client, run| {
        lifecycle.write(run.snapshot());
        if let Some(out) = identity {
            out.write(client.snapshot());
        }
        if let Some(out) = pending {
            // SAFETY: with_run holds the same UART state lock used for
            // both disjoint slots. Neither borrow crosses a driver call.
            unsafe {
                super::with_commands_locked(|ledger| {
                    out.write([ledger.pending(0), ledger.pending(1)]);
                })
            };
        }
        if let Some(out) = traffic {
            unsafe { traffic_adapter::locked(|counters| counters.snapshot(out)) };
        }
        client.running(run)
    })
}

#[cfg(all(not(target_arch = "xtensa"), feature = "workspace-host"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_uart_lifecycle_locked(
    out: &mut core::mem::MaybeUninit<super::lifecycle::Lifecycle>,
) {
    out.write(unsafe { locked(|run| run.snapshot()) });
}

#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
pub(crate) fn request_stop() -> Option<u32> {
    crate::client_adapter::workspace::with_run(|_, run| {
        if run.flags() & super::worker_adapter::STOPPING != 0 {
            return None;
        }
        // SAFETY: the same lock covers both disjoint slots.
        Some(unsafe { traffic_adapter::locked(|counters| run.stop(0, counters)) })
    })
}

// Only the supervisor can cross the generation boundary. A failed
// reset leaves the previous generation and all its counters intact.
#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
#[cfg_attr(not(target_arch = "xtensa"), unsafe(no_mangle))]
#[inline(never)]
pub(super) extern "C" fn coffee_uart_reset_run() -> bool {
    if !crate::control::signal_adapter::coffee_control_reset() {
        return false;
    }
    crate::client_adapter::workspace::with_run(|_, run| {
        // SAFETY: the UART state lock covers both run and traffic slots.
        unsafe { traffic_adapter::locked(|counters| run.reset(counters)) };
    });
    true
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_uart_run_reset_locked() -> u32 {
    unsafe { locked(|run| traffic_adapter::locked(|traffic| run.reset(traffic))) }
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_uart_run_commit_locked() -> u32 {
    unsafe { locked(Run::commit) }
}
#[cfg_attr(not(target_arch = "xtensa"), unsafe(no_mangle))]
pub(crate) unsafe extern "C" fn coffee_uart_run_stop_locked(fault: u8) -> u32 {
    unsafe { locked(|run| traffic_adapter::locked(|traffic| run.stop(fault, traffic))) }
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_uart_run_flags_locked() -> u8 {
    unsafe { locked(|run| run.flags()) }
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_uart_run_fault_locked() -> u8 {
    unsafe { locked(|run| run.fault()) }
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn coffee_uart_run_generation_locked() -> u32 {
    unsafe { locked(|run| run.generation()) }
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_uart_run_active_locked() -> u32 {
    unsafe { locked(|run| run.active()) }
}
