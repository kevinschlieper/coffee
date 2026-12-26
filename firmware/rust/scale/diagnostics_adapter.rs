//! All shared access requires the existing NimBLE owner_mux. The VM only
//! receives detached copies and never holds the lock while sorting.
use super::diagnostics::{self, Event, History, Receive, Snapshot, Status};
use core::{ffi::c_char, mem::MaybeUninit};

pub(super) struct State {
    history: History,
    receive: Receive,
}
impl State {
    // SAFETY: the empty ring and counters consist only of integers, flags and
    // opaque union bytes. Zero means no pending termination or recorded event.
    pub(super) const EMPTY: Self = unsafe { core::mem::zeroed() };
}

#[cfg(not(target_arch = "xtensa"))]
unsafe fn locked<T>(f: impl FnOnce(&mut State) -> T) -> T {
    // SAFETY: the caller holds owner_mux for the entire borrow.
    unsafe { super::lifecycle_adapter::borrowed(|radio| f(&mut radio.diagnostics)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_att_seed(counters: &Receive) {
    unsafe { locked(|s| s.receive = *counters) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_att_rx_diag_dispatch(handle: u16, opcode: u8) {
    unsafe {
        super::lifecycle_adapter::diagnostic(|radio| {
            radio.diagnostics.receive.dispatch(handle, opcode)
        })
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_att_rx_diag_notify_pullup_failure(handle: u16, result: i32) {
    unsafe {
        super::lifecycle_adapter::diagnostic(|radio| {
            radio.diagnostics.receive.failed(handle, result)
        })
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_att_rx_diag_snapshot(out: &mut MaybeUninit<Receive>) {
    out.write(unsafe { locked(|s| s.receive) });
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_link_diag_init() {
    unsafe { locked(|s| s.history.reset()) }
}

#[cfg(any(
    all(target_arch = "xtensa", feature = "ble-diagnostics"),
    feature = "scale-host"
))]
#[unsafe(no_mangle)]
extern "C" fn coffee_scale_link_event(
    kind: u8,
    handle: u16,
    generation: u32,
    at: u64,
    status: i32,
    peer: Option<&diagnostics::Parameters>,
    local: Option<&diagnostics::Parameters>,
) {
    let mut event = Event::new(at, handle, generation, kind, status);
    event.parameters(peer, local);
    record(event);
}

#[cfg(any(
    all(target_arch = "xtensa", feature = "ble-diagnostics"),
    feature = "scale-host"
))]
pub(super) fn record(mut event: Event) {
    use super::lifecycle_adapter::manager;
    unsafe extern "C" {
        safe fn coffee_scale_actual(handle: u16, out: &mut diagnostics::Actual) -> bool;
    }
    // NimBLE takes its own lock. Never hold owner_mux across the lookup.
    if event.receive(
        |e| manager(|o| e.current(o)),
        |handle, out| coffee_scale_actual(handle, out),
    ) {
        super::lifecycle_adapter::access(|radio| {
            if event.current(&radio.lifecycle) {
                radio.diagnostics.history.record(event);
            }
        });
    }
}

#[cfg(any(
    all(target_arch = "xtensa", feature = "ble-diagnostics"),
    feature = "scale-host"
))]
pub(super) fn terminated(turn: &crate::snapshots::RadioTurn, origin: u8, status: i32) {
    // Retain the identity from the request even if a callback already changed the link.
    super::lifecycle_adapter::access(|radio| {
        radio.diagnostics.history.terminate(
            turn.now_us,
            turn.link.connection,
            turn.link.generation,
            origin,
            turn.terminate_reason,
            status,
        )
    });
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_link_diag_record(event: &Event) -> u32 {
    unsafe { locked(|s| s.history.record(*event)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_link_diag_record_termination(
    time: u64,
    handle: u16,
    generation: u32,
    origin: u8,
    reason: u8,
    status: i32,
) {
    unsafe {
        locked(|s| {
            s.history
                .terminate(time, handle, generation, origin, reason, status)
        })
    }
}

#[cfg(any(
    all(target_arch = "xtensa", feature = "ble-diagnostics"),
    feature = "scale-host"
))]
impl State {
    pub(super) fn complete(&mut self, kind: u8, link: &crate::snapshots::RadioLink) {
        self.history.complete(
            kind,
            link.received_us,
            link.connection,
            link.generation,
            link.status,
        )
    }

    pub(super) fn summary(&self) -> (Receive, Status) {
        (self.receive, self.history.view.status)
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_link_diag_record_disconnect(
    time: u64,
    handle: u16,
    generation: u32,
    status: i32,
) {
    unsafe {
        locked(|s| {
            s.history
                .complete(diagnostics::DISCONNECT, time, handle, generation, status)
        })
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_link_diag_record_termination_failure(
    time: u64,
    handle: u16,
    generation: u32,
    status: i32,
) {
    unsafe {
        locked(|s| {
            s.history
                .complete(diagnostics::FAILURE, time, handle, generation, status)
        })
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_link_diag_status(out: &mut MaybeUninit<Status>) {
    out.write(unsafe { locked(|s| s.history.view.status) });
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_link_diag_snapshot(out: &mut MaybeUninit<Snapshot>) {
    // Copy directly into detached caller storage. No sort or workspace
    // conversion runs while a callback is blocked on the radio lock.
    unsafe {
        super::lifecycle_adapter::diagnostic(|radio| {
            out.as_mut_ptr()
                .copy_from_nonoverlapping(&radio.diagnostics.history.view, 1)
        });
        out.assume_init_mut().sort();
    }
}

#[unsafe(no_mangle)]
extern "C" fn coffee_scale_att_rx_diag_bucket(value: u8) -> *const c_char {
    diagnostics::bucket(value).as_ptr()
}

#[unsafe(no_mangle)]
extern "C" fn coffee_scale_link_diag_kind_name(value: u8) -> *const c_char {
    diagnostics::kind(value).as_ptr()
}

#[unsafe(no_mangle)]
extern "C" fn coffee_scale_link_diag_origin_name(value: u8) -> *const c_char {
    diagnostics::origin(value).as_ptr()
}
