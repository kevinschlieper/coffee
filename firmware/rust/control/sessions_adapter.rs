//! Synchronous control-session inputs. All borrows end before the
//! caller can release the control mutex.
use super::*;

#[unsafe(no_mangle)]
extern "C" fn coffee_control_admit(
    core: &mut Core,
    ledger: &mut RequestLedger,
    session: &crate::client::Session,
    runtime: &crate::client::Id,
    profile: &crate::client::Id,
    generation: u32,
    now: u64,
    lease_ms: u32,
    service: bool,
    wake: &mut bool,
) -> bool {
    let request = admission::Request {
        session,
        runtime,
        profile,
        generation,
        lease_ms,
        service,
    };
    let result = core.admit(ledger, request, now);
    *wake = result.unwrap_or(false);
    result.is_some()
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_open_with_role(
    core: Option<&mut Core>,
    id: *const u8,
    runtime: *const u8,
    profile: *const u8,
    generation: u32,
    now: u64,
    ms: u32,
    service: bool,
) -> u32 {
    let (Some(c), Some(id), Some(runtime), Some(profile)) = (
        core,
        unsafe { name(&id, 64) },
        unsafe { name(&runtime, 65) },
        unsafe { name(&profile, 65) },
    ) else {
        return INVALID;
    };
    if id.is_empty() || runtime.is_empty() || profile.is_empty() || generation == 0 || !lease(ms) {
        return INVALID;
    }
    c.open(id, runtime, profile, generation, deadline(now, ms), service)
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_open(
    core: Option<&mut Core>,
    id: *const u8,
    runtime: *const u8,
    profile: *const u8,
    generation: u32,
    now: u64,
    ms: u32,
) -> u32 {
    unsafe { coffee_control_open_with_role(core, id, runtime, profile, generation, now, ms, false) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_close(core: Option<&mut Core>, id: *const u8) -> u32 {
    let Some(c) = core else {
        return INVALID;
    };
    if id.is_null() {
        return INVALID;
    }
    if !c.session.active || !unsafe { c.matches(id) } {
        return SESSION;
    }
    c.close();
    OK
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_renew(
    core: Option<&mut Core>,
    id: *const u8,
    now: u64,
    ms: u32,
    out: Output<u64>,
) -> u32 {
    let Some(c) = core else {
        return INVALID;
    };
    if id.is_null() || !lease(ms) {
        return INVALID;
    }
    if !unsafe { c.matches(id) } {
        return SESSION;
    }
    let mut expiry = 0;
    let result = c.renew(now, ms, &mut expiry);
    if result == OK
        && let Some(out) = out
    {
        out.write(expiry);
    }
    result
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_publish(
    core: Option<&mut Core>,
    id: *const u8,
    plan: Option<&Plan>,
    expected: u32,
    now: u64,
    out: Output<u32>,
) -> u32 {
    let (Some(c), Some(plan)) = (core, plan) else {
        return INVALID;
    };
    if id.is_null() || !plan.valid() {
        return INVALID;
    }
    if !unsafe { c.matches(id) } {
        return SESSION;
    }
    let result = c.publish(plan, expected, now);
    if result == OK
        && let Some(out) = out
    {
        out.write(c.plan().generation);
    }
    result
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_inject(
    core: Option<&mut Core>,
    id: *const u8,
    direction: u32,
    bytes: *const u8,
    len: usize,
    request: u32,
    now: u64,
    ms: u32,
) -> u32 {
    let Some(c) = core else {
        return INVALID;
    };
    let d = direction as usize;
    if d >= 2 || id.is_null() || bytes.is_null() || request == 0 || !lease(ms) {
        return INVALID;
    }
    if !unsafe { c.matches(id) } {
        return SESSION;
    }
    // Validate the frame extent before constructing a slice. Never
    // retain bytes belonging to the caller.
    if len > 64 {
        return INVALID;
    }
    c.inject(
        d,
        unsafe { core::slice::from_raw_parts(bytes, len) },
        request,
        now,
        ms,
    )
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub extern "C" fn coffee_control_take_injection(
    core: Option<&mut Core>,
    direction: u32,
    boundary: u32,
    now: u64,
    out: Output<Event>,
) -> bool {
    let (Some(c), Some(out)) = (core, out) else {
        return false;
    };
    c.take_injection(direction, boundary, now, out).is_some()
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub extern "C" fn coffee_control_finish_injection(
    core: Option<&mut Core>,
    direction: u32,
    request: u32,
    enqueued: usize,
    complete: bool,
    cancelled: bool,
) {
    sessions::finish_injection(core, direction, request, enqueued, complete, cancelled)
}
