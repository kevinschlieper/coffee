//! Single-threaded C fixtures use the same Rust timer operations as
//! the manager. Only this test adapter accepts raw IDs or nullable owners.
use crate::scale::{lifecycle_adapter, timer::*};
use core::mem::MaybeUninit;

// Isolated phase traces use strings from the host. Telemetry supplies a
// complete fixed-width ID and calls the same state transition directly.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_bookoo_timer_phase_observe(
    observer: Option<&mut Observer>,
    ptr: *const u8,
    epoch: u32,
    live: bool,
    pending: bool,
    observed: u64,
    shot_start: u64,
    preinfusion: bool,
    failure: u8,
    has_normal: bool,
    normal: u64,
    has_end: bool,
    end: u64,
    qualified: bool,
    out: Option<&mut MaybeUninit<Event>>,
) -> bool {
    let Some(out) = out else { return false };
    let event = out.write(Event::EMPTY);
    let Some(o) = observer else { return false };
    let Some(id) = (unsafe { crate::id_adapter::shot_id(ptr) }) else {
        return false;
    };
    phase::Phase {
        id: &id,
        epoch,
        live,
        pending,
        observed,
        shot_start,
        preinfusion,
        failure,
        has_normal,
        normal,
        has_end,
        end,
        qualified,
    }
    .apply(o, event)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_event_queue_init(out: Option<&mut MaybeUninit<Queue>>) {
    if let Some(q) = out {
        q.write(Queue::EMPTY);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_event_queue_pop(
    q: Option<&mut Queue>,
    out: Option<&mut MaybeUninit<Event>>,
) -> bool {
    let (Some(q), Some(out)) = (q, out) else {
        return false;
    };
    let Some(event) = q.pop() else {
        return false;
    };
    out.write(event);
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_owner_init(out: Option<&mut MaybeUninit<Owner>>) {
    if let Some(o) = out {
        o.write(Owner::IDLE);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_next_command(owner: Option<&Owner>) -> u8 {
    owner.map_or(0, Owner::next)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_is_active(owner: Option<&Owner>) -> bool {
    owner.is_some_and(Owner::active)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_deadline_us(owner: Option<&Owner>) -> u64 {
    owner.map_or(0, Owner::deadline_us)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_command_payload(
    cmd: u8,
    out: Option<&mut MaybeUninit<[u8; 6]>>,
) -> bool {
    let (Some(out), Some(bytes)) = (out, payload_for(cmd)) else {
        return false;
    };
    out.write(bytes);
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_event_queue_push(
    q: Option<&mut Queue>,
    event: Option<&Event>,
) -> bool {
    let Some(q) = q else { return false };
    event_queue_push(q, event)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_skip(
    owner: Option<&mut Owner>,
    event: Option<&Event>,
    reason: u8,
) {
    let (Some(o), Some(e)) = (owner, event) else {
        return;
    };
    skip(o, e, reason)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_begin(
    owner: Option<&mut Owner>,
    event: Option<&Event>,
    ready: u64,
    generation: u32,
    kind: u8,
    address: Option<&[u8; 6]>,
    now: u64,
    timeout: u64,
) -> bool {
    let (Some(o), Some(e)) = (owner, event) else {
        return false;
    };
    begin(o, e, ready, generation, kind, address, now, timeout)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_start(
    owner: Option<&mut Owner>,
    event: Option<&Event>,
) -> bool {
    let (Some(o), Some(e)) = (owner, event) else {
        return false;
    };
    start(o, e)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_end(
    owner: Option<&mut Owner>,
    event: Option<&Event>,
    now: u64,
    timeout: u64,
) -> bool {
    let (Some(o), Some(e)) = (owner, event) else {
        return false;
    };
    end(o, e, now, timeout)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_mark_submitted(
    owner: Option<&mut Owner>,
    cmd: u8,
    now: u64,
    timeout: u64,
) -> bool {
    let Some(o) = owner else { return false };
    mark_submitted(o, cmd, now, timeout)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_complete(
    owner: Option<&mut Owner>,
    cmd: u8,
    status: i32,
    now: u64,
) -> bool {
    let Some(o) = owner else { return false };
    complete(o, cmd, status, now)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_expire(owner: Option<&mut Owner>, now: u64) -> bool {
    let Some(o) = owner else { return false };
    expire(o, now)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_connection_lost(
    owner: Option<&mut Owner>,
    generation: u32,
    status: i32,
) {
    let Some(o) = owner else { return };
    connection_lost(o, generation, status)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_link_matches(
    owner: Option<&Owner>,
    generation: u32,
    kind: u8,
    address: Option<&[u8; 6]>,
) -> bool {
    let Some(owner) = owner else { return false };
    link_matches(owner, generation, kind, address)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_bookoo_timer_write_pending(owner: Option<&Owner>) -> bool {
    let Some(owner) = owner else { return false };
    write_pending(owner)
}

// Isolated timer fixtures enter with exclusive access to this same
// radio instance. They cannot install a separate timer or queue.
unsafe fn locked<T>(f: impl FnOnce(&mut Owner, &mut Queue) -> T) -> T {
    unsafe { lifecycle_adapter::borrowed(|radio| f(&mut radio.timer, &mut radio.events)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_timer_admit(
    event: &Event,
    online: bool,
    now: u64,
    timeout: u64,
    invalid_state: i32,
) -> bool {
    unsafe {
        locked(|owner, events| admit(owner, events, event, online, now, timeout, invalid_state))
    }
}

#[cfg(feature = "machine-host")]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_timer_take(out: Option<&mut MaybeUninit<Event>>) -> bool {
    lifecycle_adapter::access(|radio| {
        let queue = &mut radio.events;
        let Some(out) = out else {
            return queue.has_event();
        };
        let Some(event) = queue.pop() else {
            return false;
        };
        out.write(event);
        true
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_timer_drain(link: &Link, now: u64, timeout: u64) -> bool {
    unsafe { locked(|owner, events| drain(owner, events, link, now, timeout)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_timer_prepare(
    link: &Link,
    busy: bool,
    now: u64,
    timeout: u64,
    invalid_state: i32,
    payload: &mut MaybeUninit<[u8; 6]>,
) -> u8 {
    let mut bytes = [0; 6];
    let command = unsafe {
        locked(|owner, _| prepare(owner, link, busy, now, timeout, invalid_state, &mut bytes))
    };
    if command != 0 {
        payload.write(bytes);
    }
    command
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_timer_receipt(
    generation: u32,
    kind: u8,
    address: Option<&[u8; 6]>,
    submitted: u8,
    result: i32,
    now: u64,
) -> bool {
    unsafe { locked(|owner, _| receipt(owner, generation, kind, address, submitted, result, now)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_timer_snapshot(out: &mut MaybeUninit<Status>) -> u32 {
    unsafe {
        locked(|owner, queue| {
            let (status, drops) = owner.summary(queue);
            out.write(status);
            drops
        })
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_timer_expire(now: u64) -> bool {
    unsafe { locked(|owner, _| expire(owner, now)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_timer_connection_lost(generation: u32, status: i32) {
    unsafe { locked(|owner, _| connection_lost(owner, generation, status)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_timer_write_pending() -> bool {
    unsafe { locked(|owner, _| write_pending(owner)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_timer_deadline_us() -> u64 {
    unsafe { locked(|owner, _| owner.wake_deadline()) }
}
