//! C entry points require the same owner_mux as the lifecycle. All
//! outputs are copies. No reference survives a call to a queue or NimBLE.
#[cfg(not(target_arch = "xtensa"))]
use super::super::lifecycle::discovery::Action;
use super::super::lifecycle::discovery::{Candidate, Peer};
use super::locked;
use core::mem::MaybeUninit;

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_configure_locked(device: &Peer) -> bool {
    unsafe { locked(|o| o.configure(*device)) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_selected_locked(out: Option<&mut MaybeUninit<Peer>>) -> bool {
    let Some(peer) = (unsafe { locked(|o| o.search.selected()) }) else {
        return false;
    };
    if let Some(out) = out {
        out.write(peer);
    }
    true
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_dial_started_locked(generation: u32, peer: &Peer) {
    unsafe { locked(|o| o.dial_started(generation, *peer)) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_peer_locked(kind: &mut u8, address: &mut [u8; 6]) -> bool {
    unsafe { locked(|o| o.peer(kind, address)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_candidates_locked(
    out: &mut [MaybeUninit<Candidate>; 8],
    generation: &mut MaybeUninit<u32>,
) -> u8 {
    unsafe {
        locked(|o| {
            generation.write(o.search.generation());
            let rows = o.search.rows();
            for (src, dst) in rows.iter().zip(out) {
                dst.write(*src);
            }
            rows.len() as u8
        })
    }
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_reserve_scan_locked() -> bool {
    unsafe { locked(|o| o.reserve_scan()) }
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_reserve_selection_locked(
    id: u8,
    generation: u32,
    out: &mut MaybeUninit<Candidate>,
) -> bool {
    let Some(candidate) = (unsafe { locked(|o| o.reserve_selection(id, generation)) }) else {
        return false;
    };
    out.write(candidate);
    true
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_submitted_locked(ok: bool) {
    unsafe { locked(|o| o.submitted(ok)) }
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_manual_queued_locked() -> bool {
    unsafe { locked(|o| o.search.queued()) }
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_next_discovery_locked(now: u64, peer: &mut Peer) -> Action {
    unsafe { locked(|o| o.next_discovery(now, peer)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_waiting_locked() -> bool {
    unsafe { locked(|o| o.waiting()) }
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_resume_locked(now: u64, peer: &mut Peer) -> Action {
    unsafe { locked(|o| o.resume(now, peer)) }
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_scan_begin_locked(duration_ms: &mut MaybeUninit<i32>) -> u32 {
    let Some((generation, ms)) = (unsafe { locked(|o| o.start_scan()) }) else {
        return 0;
    };
    duration_ms.write(ms);
    generation
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_scan_observe_locked(
    generation: u32,
    candidate: &Candidate,
) -> bool {
    unsafe { locked(|o| o.observe(generation, candidate)) }
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_scan_error_locked(error: i32, now: u64) {
    unsafe { locked(|o| o.scan_error(error, now)) }
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_scan_finish_locked(
    generation: u32,
    error: i32,
    now: u64,
    peer: &mut Peer,
) -> bool {
    unsafe { locked(|o| o.finish_scan(generation, error, now, peer)) }
}

#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
mod admission {
    use super::*;
    unsafe extern "C" {
        fn coffee_scale_lifecycle_enter();
        fn coffee_scale_leave();
        fn coffee_scale_request_queue_ready() -> bool;
        fn coffee_scale_enqueue_discovery_locked() -> bool;
        safe fn coffee_scale_signal_manager();
        safe fn coffee_scale_record_selection(candidate: &Candidate, generation: u32);
    }

    #[repr(u8)]
    #[derive(PartialEq)]
    enum ResultCode {
        Refused,
        Full,
        Queued,
    }

    fn send(selection: Option<(u8, u32, &mut MaybeUninit<Candidate>)>) -> ResultCode {
        let mut record = None;
        // Hold owner_mux across the zero-wait send so the manager cannot
        // consume an uncommitted reservation. No Owner loan spans the send.
        unsafe { coffee_scale_lifecycle_enter() };
        let reserved = unsafe { coffee_scale_request_queue_ready() }
            && unsafe {
                locked(|owner| {
                    let Some((id, generation, out)) = selection else {
                        return owner.reserve_scan();
                    };
                    let Some(candidate) = owner.reserve_selection(id, generation) else {
                        return false;
                    };
                    record = Some((out.write(candidate), owner.link_view().generation));
                    true
                })
            };
        let result = if reserved {
            let queued = unsafe { coffee_scale_enqueue_discovery_locked() };
            unsafe { locked(|owner| owner.submitted(queued)) };
            if queued {
                ResultCode::Queued
            } else {
                ResultCode::Full
            }
        } else {
            ResultCode::Refused
        };
        unsafe { coffee_scale_leave() };
        if result == ResultCode::Queued {
            if let Some((candidate, generation)) = record {
                coffee_scale_record_selection(candidate, generation);
            }
            coffee_scale_signal_manager();
        }
        result
    }

    #[unsafe(no_mangle)]
    extern "C" fn coffee_scale_scan() -> ResultCode {
        send(None)
    }
    #[unsafe(no_mangle)]
    extern "C" fn coffee_scale_select(
        id: u8,
        generation: u32,
        out: &mut MaybeUninit<Candidate>,
    ) -> ResultCode {
        send(Some((id, generation, out)))
    }
}
