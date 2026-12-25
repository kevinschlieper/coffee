//! A diagnostic capture owns its storage for the rest of the boot.
//! Allocation, payload copies and the radio call run without owner_mux.
#![forbid(unsafe_code)]
use super::{
    capture_adapter::{self as port, Mbuf, Transfer},
    start_adapter::{now, signal},
    trace::{Packet, Trace},
};

#[repr(C)]
pub(super) struct Receipt {
    id: u32,
    state: u8,
    available: bool,
    failed: bool,
    stopped: bool,
}

pub(super) fn arm(seconds: u32) -> Receipt {
    let available = match port::with(Trace::reserve_storage) {
        1 => true,
        2 => port::allocate(),
        _ => false,
    };
    let at = now();
    let result = port::with(|trace| {
        let id = if available {
            trace.start(at, seconds.saturating_mul(1000))
        } else {
            0
        };
        Receipt {
            id,
            available,
            state: trace.view.state,
            failed: trace.failed,
            stopped: false,
        }
    });
    if result.id != 0 {
        signal();
    }
    result
}

pub(super) fn stop() -> Receipt {
    let at = now();
    let result = port::with(|trace| Receipt {
        stopped: trace.stop(at),
        id: trace.view.capture_id,
        state: trace.view.state,
        available: trace.view.capacity != 0,
        failed: trace.failed,
    });
    signal();
    result
}

pub(super) fn packet(direction: u8, handle: u16, cid: u16, source: Mbuf, length: usize) -> u64 {
    let time = now();
    let transfer = port::with(|trace| {
        let generation = trace.generation(handle);
        let packet = Packet {
            time,
            direction,
            handle,
            generation,
            cid,
        };
        Transfer::reserve(trace, packet, length)
    });
    let Some(transfer) = transfer else { return 0 };
    let cookie = transfer.cookie();
    if let Some(ok) = transfer.copy(source) {
        port::with(|trace| trace.copied(cookie, ok));
    }
    cookie
}

pub(super) fn fault(handle: u16, cid: u16, result: i32) -> u64 {
    let time = now();
    port::with(|trace| {
        let packet = Packet {
            time,
            direction: 1,
            handle,
            cid,
            generation: trace.generation(handle),
        };
        trace
            .reserve(packet, 0, Some(result))
            .map_or(0, |(cookie, _, _)| cookie)
    })
}

pub(super) fn terminate(handle: u16, cid: u16, opcode: u8, timeout: i32, reason: u8) -> i32 {
    let time = now();
    let generation = port::with(|trace| trace.generation(handle));
    let result = port::terminate(handle, reason);
    if generation != 0 {
        let packet = Packet {
            time,
            direction: 0,
            handle,
            generation,
            cid,
        };
        port::with(|trace| trace.timeout(packet, opcode, timeout, reason, result));
    }
    result
}
