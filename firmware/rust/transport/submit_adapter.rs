//! The binding lends its byte span only for a synchronous submission.
//! The queue receives a value copy and no reference to the caller.
use super::{
    command::*,
    receipt_adapter::change,
    receipts::{Commands, Dispatch},
};
use crate::{
    control::Core,
    snapshots::{CommandReceipt, UartTransfer},
};
use core::{ffi::c_void, mem::MaybeUninit, ptr::null_mut};

unsafe extern "C" {
    fn coffee_uart_send_command(queue: *mut c_void, item: &UartTransfer) -> bool;
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    safe fn coffee_data_plane_pump_strength_startup_notify();
}

pub(super) struct Producer {
    queue: *mut c_void,
}
impl Producer {
    pub(super) fn now(&self) -> u64 {
        crate::client_adapter::workspace::clock()
    }
    pub(super) fn notify(&self) {
        #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
        crate::boot_adapter::notify_pump();
        #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
        coffee_data_plane_pump_strength_startup_notify();
    }
    pub(super) fn control(&self, op: impl FnOnce(&mut Core, u64) -> bool) -> Option<bool> {
        crate::control::signal_adapter::transaction(|core, _| {
            let wake = op(core, self.now());
            (wake, wake)
        })
    }
    pub(super) fn reserve(
        &mut self,
        item: &mut UartTransfer,
        begin: impl FnOnce(&mut Commands, u8) -> Dispatch,
    ) -> Dispatch {
        let (decision, target) = change(|state| {
            let (target, flags) = super::lifecycle::queues_adapter::sender(item.direction);
            // SAFETY: change holds the state lock shared by the client
            // and the independent command ledger. Neither borrow escapes.
            let client = unsafe {
                crate::client_adapter::admission_locked(item.direction, &mut item.run_generation)
            };
            (begin(state, flags | client), target)
        });
        if matches!(decision, Dispatch::Send(_)) {
            self.queue = target;
        }
        decision
    }
    pub(super) fn send(&mut self, item: &UartTransfer) -> bool {
        let target = core::mem::replace(&mut self.queue, null_mut());
        // SAFETY: the pending reservation pins the queue through finish,
        // even if the worker has already consumed and retired the ticket.
        !target.is_null() && unsafe { coffee_uart_send_command(target, item) }
    }
    pub(super) fn finish(&self, finish: impl FnOnce(&mut Commands)) {
        change(finish)
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_command_submit(
    direction: u32,
    bytes: *const u8,
    len: usize,
    out: &mut MaybeUninit<CommandReceipt>,
) -> u8 {
    if bytes.is_null() {
        return INVALID;
    }
    let Some(port) = super::forward::command_port(direction, len) else {
        return INVALID;
    };
    // SAFETY: the binding provides an immutable byte span of this length.
    // The Rust owner copies it before performing a single driver operation.
    let payload = unsafe { core::slice::from_raw_parts(bytes, len) };
    Producer { queue: null_mut() }.submit(port, payload, out)
}
