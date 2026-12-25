//! Synchronous client entry points and the radio lock domain.
use super::{
    client::{self, ResultCode},
    lifecycle::{Owner, discovery::Candidate},
    lifecycle_adapter::manager,
    tare::{self, Admission, Tare},
    timer,
};
use core::mem::MaybeUninit;

unsafe extern "C" {
    #[link_name = "coffee_scale_request_queue_ready"]
    pub(super) safe fn queue_ready() -> bool;
    #[link_name = "coffee_scale_manager_ready"]
    pub(super) safe fn manager_ready() -> bool;
    // The RTOS only copies the request. This call cannot wait or reenter Rust.
    #[link_name = "coffee_scale_send_request_locked"]
    pub(super) safe fn send(item: &crate::snapshots::RadioRequest) -> bool;
}

pub(super) fn radio<T>(f: impl FnOnce(&mut Owner, &mut Tare) -> T) -> T {
    // SAFETY: the single owner_mux serializes both disjoint records.
    manager(|owner| unsafe { tare::adapter::locked(|tare| f(owner, tare)) })
}

pub(super) fn timer<T>(f: impl FnOnce(&Owner, &mut timer::Owner, &mut timer::Queue) -> T) -> T {
    // SAFETY: the timer records are in the same lock domain as lifecycle.
    manager(|owner| unsafe { timer::adapter::locked(|timer, events| f(owner, timer, events)) })
}

#[cfg(any(feature = "ble-diagnostics", not(target_arch = "xtensa")))]
pub(super) fn trace<T>(f: impl FnOnce(&mut Owner, &mut super::trace::Trace) -> T) -> T {
    // SAFETY: the trace metadata and lifecycle share owner_mux.
    manager(|owner| unsafe { super::trace_adapter::locked(|trace| f(owner, trace)) })
}

#[cfg(any(feature = "ble-diagnostics", not(target_arch = "xtensa")))]
#[unsafe(no_mangle)]
extern "C" fn coffee_scale_birth(handle: u16, generation: u32) {
    super::manager::trace_connection(handle, generation, super::start_adapter::now(), true);
}

#[unsafe(no_mangle)]
extern "C" fn coffee_scale_configure(kind: u8, text: &[u8; 17]) -> ResultCode {
    client::configure(kind, text)
}
#[unsafe(no_mangle)]
extern "C" fn coffee_scale_scan() -> ResultCode {
    client::discovery(None)
}
#[unsafe(no_mangle)]
extern "C" fn coffee_scale_select(
    id: u8,
    generation: u32,
    out: &mut MaybeUninit<Candidate>,
) -> ResultCode {
    client::discovery(Some((id, generation, out)))
}
#[cfg(any(feature = "ble-diagnostics", not(target_arch = "xtensa")))]
#[unsafe(no_mangle)]
extern "C" fn coffee_scale_probe(kind: u8, ticket: &mut u32) -> ResultCode {
    client::probe(kind, ticket)
}
#[unsafe(no_mangle)]
extern "C" fn coffee_scale_tare(ack: u32, ticket: &mut u32) -> Admission {
    client::tare(ack, false, ticket)
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_auto_tare(ack: u32, ticket: &mut u32) -> Admission {
    client::tare(ack, true, ticket)
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_scale_timer_event(
    event: Option<&timer::Event>,
    timeout: u64,
    invalid: i32,
) -> bool {
    event.is_some_and(|event| client::timer_event(event, timeout, invalid))
}
