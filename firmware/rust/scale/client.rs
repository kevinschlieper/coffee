//! Synchronous scale requests. The queue copies one bounded value while
//! owner_mux protects the reservation. Record and wake only after unlock.
#![forbid(unsafe_code)]
use super::{
    Event, client_adapter as port,
    lifecycle::{
        FAILED,
        discovery::{Candidate, Peer},
    },
    lifecycle_adapter::manager,
    start_adapter::{manager_ready, now, signal},
    tare::Admission,
    timer,
};
use crate::{
    inbox::submit,
    recorder::constants::{
        SCALE_QUALITY, SCALE_REASON_DEVICE_SELECTION, SCALE_REASON_TARE_REQUEST,
    },
    snapshots::RadioRequest,
};
use core::mem::MaybeUninit;

#[repr(u8)]
#[derive(PartialEq)]
pub(super) enum ResultCode {
    Refused,
    Full,
    Queued,
    #[cfg(any(not(target_arch = "xtensa"), feature = "ble-diagnostics"))]
    Busy,
    Invalid = 4,
}

pub(super) fn selection(received_us: u64, peer: Peer, generation: u32) {
    submit::scale(&Event {
        kind: SCALE_QUALITY,
        reason: SCALE_REASON_DEVICE_SELECTION,
        quality_flags: super::quality::flags(SCALE_REASON_DEVICE_SELECTION),
        received_us,
        generation,
        address_type: peer.kind,
        address: peer.bytes,
        count: 1,
        ..Event::EMPTY
    });
}

fn nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

fn parse(kind: u8, text: &[u8; 17]) -> Option<Peer> {
    if kind > 1 {
        return None;
    }
    let mut bytes = [0; 6];
    for (out, pair) in bytes.iter_mut().rev().zip(text.chunks(3)) {
        let ([high, low, b':'] | [high, low]) = *pair else {
            return None;
        };
        *out = nibble(high)? << 4 | nibble(low)?;
    }
    Some(Peer { kind, bytes })
}

pub(super) fn configure(kind: u8, text: &[u8; 17]) -> ResultCode {
    let Some(peer) = parse(kind, text) else {
        return ResultCode::Invalid;
    };
    if !manager(|owner| owner.configure(peer)) {
        return ResultCode::Refused;
    }
    selection(now(), peer, 0);
    ResultCode::Queued
}

pub(super) fn discovery(candidate: Option<(u8, u32, &mut MaybeUninit<Candidate>)>) -> ResultCode {
    let mut selected = None;
    let result = manager(|owner| {
        if !port::queue_ready() {
            return ResultCode::Refused;
        }
        if let Some((id, generation, out)) = candidate {
            let Some(row) = owner.reserve_selection(id, generation) else {
                return ResultCode::Refused;
            };
            selected = Some((row.peer, owner.link_view().generation));
            out.write(row);
        } else if !owner.reserve_scan() {
            return ResultCode::Refused;
        }
        let queued = port::send(&RadioRequest::discovery());
        owner.submitted(queued);
        if queued {
            ResultCode::Queued
        } else {
            ResultCode::Full
        }
    });
    if result == ResultCode::Queued {
        if let Some((peer, generation)) = selected {
            selection(now(), peer, generation);
        }
        signal();
    }
    result
}

#[cfg(any(feature = "ble-diagnostics", not(target_arch = "xtensa")))]
pub(super) fn probe(kind: u8, ticket: &mut u32) -> ResultCode {
    let result = port::radio(|owner, tare| {
        let Some(id) = owner.probe_request(kind.into(), !tare.busy() && port::queue_ready()) else {
            return ResultCode::Refused;
        };
        if id == 0 {
            return ResultCode::Busy;
        }
        if !port::send(&RadioRequest::probe(kind, id)) {
            return ResultCode::Full;
        }
        owner.probe_commit(kind.into(), id);
        *ticket = id;
        ResultCode::Queued
    });
    if result == ResultCode::Queued {
        signal();
    }
    result
}

pub(super) fn tare(ack: u32, automatic: bool, ticket: &mut u32) -> Admission {
    let started = now();
    let (result, view) = port::radio(|owner, tare| {
        tare.admit(owner, ack, started, automatic, |id| {
            port::send(&RadioRequest::tare(id, automatic))
        })
    });
    match result {
        Admission::Refused if !automatic && view.pending != 0 => Admission::Pending,
        Admission::Refused if !automatic && view.id == 0 && ack != 0 => Admission::NoPrior,
        Admission::Accepted => {
            *ticket = view.id;
            if !automatic {
                let mut event =
                    super::publication::tare_event(&view, SCALE_REASON_TARE_REQUEST, started);
                event.detail_status = view.acknowledged as i32;
                submit::scale(&event);
            }
            signal();
            Admission::Accepted
        }
        other => other,
    }
}

pub(super) fn timer_event(event: &timer::Event, timeout: u64, invalid: i32) -> bool {
    let at = now();
    let accepted = port::timer(|lifecycle, timer, events| {
        let online =
            lifecycle.view.status.state != FAILED && port::queue_ready() && manager_ready();
        timer::admit(timer, events, event, online, at, timeout, invalid)
    });
    if accepted {
        signal();
    }
    accepted
}
