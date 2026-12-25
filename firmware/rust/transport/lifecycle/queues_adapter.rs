//! Only the supervisor changes queue membership. A worker grant pins a
//! receiver until completion. A producer pins the command queue with
//! a ledger reservation under the UART state lock.
use super::*;
use core::{
    cell::UnsafeCell,
    ffi::c_void,
    ptr::null_mut,
    sync::atomic::{AtomicPtr, Ordering},
};
type Raw = *mut c_void;
struct Port {
    set: AtomicPtr<c_void>,
    commands: AtomicPtr<c_void>,
    events: AtomicPtr<c_void>,
}
static PORTS: [Port; 2] = [const {
    Port {
        set: AtomicPtr::new(null_mut()),
        commands: AtomicPtr::new(null_mut()),
        events: AtomicPtr::new(null_mut()),
    }
}; 2];

// Opaque IDF events. The driver checks size and alignment at compile time.
// Only the supervisor touches these slots, one port installation at a time.
struct Event(UnsafeCell<[usize; 3]>);
unsafe impl Sync for Event {}
static SAVED: [Event; EVENT_DEPTH as usize] =
    [const { Event(UnsafeCell::new([0; 3])) }; EVENT_DEPTH as usize];

unsafe extern "C" {
    fn uart_port_io(op: u8, port: u32, member: Raw, set: Raw, output: &mut Raw, event: Raw) -> i32;
    fn coffee_uart_pop_command(queue: Raw, ticket: &mut u32) -> bool;
}

pub(super) fn pop(port: u32, ticket: &mut u32) -> bool {
    let Some(slot) = PORTS.get(port as usize) else {
        return false;
    };
    let queue = slot.commands.load(Ordering::Acquire);
    // SAFETY: cleanup was admitted by the sole supervisor after join.
    !queue.is_null() && unsafe { coffee_uart_pop_command(queue, ticket) }
}

pub(in crate::transport) fn sender(port: u8) -> (Raw, u8) {
    use crate::transport::command::{MEMBER, QUEUE};
    let Some(slot) = PORTS.get(usize::from(port)) else {
        return (null_mut(), 0);
    };
    let queue = slot.commands.load(Ordering::Acquire);
    let joined = !slot.set.load(Ordering::Acquire).is_null();
    (
        queue,
        (if queue.is_null() { 0 } else { QUEUE }) | (if joined { MEMBER } else { 0 }),
    )
}

pub(super) fn operate(op: u8, port: u32, index: u32) -> i32 {
    let Some(slot) = PORTS.get(port as usize) else {
        return -1;
    };
    let (events, commands, set) = (
        slot.events.load(Ordering::Acquire),
        slot.commands.load(Ordering::Acquire),
        slot.set.load(Ordering::Acquire),
    );
    let event = if matches!(op, TAKE_EVENT | REPLAY) {
        let Some(record) = SAVED.get(index as usize) else {
            return -1;
        };
        record.0.get().cast()
    } else {
        null_mut()
    };
    let member = match op {
        ADD_COMMANDS | REMOVE_COMMANDS | FREE_COMMANDS | COMMANDS_EMPTY => commands,
        ADD_EVENTS | REMOVE_EVENTS | REPLAY | TAKE_EVENT | EVENTS_EMPTY => events,
        FREE_SET | SET_EMPTY => set,
        _ => null_mut(),
    };
    let mut output = null_mut();
    // SAFETY: the owner serializes all operations and each synchronous
    // driver call may touch only its selected handle and staging slot.
    let result = unsafe { uart_port_io(op, port, member, set, &mut output, event) };
    if result != OK {
        // IDF may have written a queue even on a failed install.
        return result;
    }
    let destination = match op {
        ALLOC_COMMANDS | FREE_COMMANDS => &slot.commands,
        ALLOC_SET | FREE_SET => &slot.set,
        INSTALL_DRIVER | DELETE_DRIVER => &slot.events,
        SELECT_NEXT => {
            return if output.is_null() {
                0
            } else if output == events {
                1
            } else if output == commands {
                2
            } else {
                -1
            };
        }
        _ => return OK,
    };
    destination.store(output, Ordering::Release);
    OK
}

#[cfg(target_arch = "xtensa")]
#[derive(Default)]
pub(in crate::transport) struct Receiver {
    set: Raw,
    events: Raw,
    commands: Raw,
}

#[cfg(target_arch = "xtensa")]
impl Receiver {
    pub(in crate::transport) fn acquire(&mut self, port: usize) {
        if let Some(slot) = PORTS.get(port) {
            self.set = slot.set.load(Ordering::Acquire);
            self.commands = slot.commands.load(Ordering::Acquire);
            self.events = slot.events.load(Ordering::Acquire);
        }
    }

    pub(in crate::transport) fn next(
        &self,
        op: u8,
        transfer: &mut crate::snapshots::UartTransfer,
    ) -> i32 {
        unsafe extern "C" {
            fn receive_worker_member(
                set: Raw,
                commands: Raw,
                events: Raw,
                op: u8,
                transfer: &mut crate::snapshots::UartTransfer,
            ) -> i32;
        }
        // SAFETY: used only between a grant and its completion. A join
        // failure leaves the worker's entire queue set intact.
        unsafe { receive_worker_member(self.set, self.commands, self.events, op, transfer) }
    }
}
