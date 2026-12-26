//! Compatibility calls from individual control fixtures and the VM bridge.
use super::*;

// End both shared borrows before obtaining exclusive access to the owner.
unsafe fn access<'a>(
    core: *mut Core,
    id: *const u8,
    owner: u32,
    now: u64,
) -> Result<&'a mut Core, u32> {
    if core.is_null() || id.is_null() || owner == 0 {
        return Err(INVALID);
    }
    if !unsafe { (*core).matches(id) } {
        return Err(SESSION);
    }
    let c = unsafe { &mut *core };
    c.admit_owner(owner, now)?;
    Ok(c)
}

macro_rules! admit {
    ($c:expr,$id:expr,$owner:expr,$now:expr) => {
        match unsafe { access($c, $id, $owner, $now) } {
            Err(code) => return code,
            Ok(c) => c,
        }
    };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_service_claim(
    core: *mut Core,
    id: *const u8,
    owner: u32,
    enabled: Option<&[bool; 2]>,
    descriptors: Option<&[Descriptor; 2]>,
    masks: Option<&Masks>,
    now: u64,
    ms: u32,
) -> u32 {
    let (Some(enabled), Some(desc), Some(masks)) = (enabled, descriptors, masks) else {
        return INVALID;
    };
    if !lease(ms) {
        return INVALID;
    }
    let c = admit!(core, id, owner, now);
    c.claim(owner, enabled, desc, masks, now, ms)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_service_program(
    core: *mut Core,
    id: *const u8,
    owner: u32,
    direction: u32,
    after: u32,
    repeat: bool,
    hold: bool,
    count: u8,
    steps: *const ProgramStep,
    now: u64,
) -> u32 {
    let d = direction as usize;
    if d >= 2 || steps.is_null() || !(1..=8).contains(&count) || (hold && (repeat || count != 1)) {
        return INVALID;
    }
    let c = admit!(core, id, owner, now);
    let steps = unsafe { core::slice::from_raw_parts(steps, count as usize) };
    c.program(owner, d, after, repeat, hold, steps)
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_service_program_window(
    core: *mut Core,
    id: *const u8,
    owner: u32,
    direction: u32,
    origin_us: u64,
    period_us: u32,
    on_us: u32,
    value_offset: u8,
    on_value: u8,
    now: u64,
) -> u32 {
    let d = direction as usize;
    if d >= 2 || period_us == 0 || on_us > period_us {
        return INVALID;
    }
    let c = admit!(core, id, owner, now);
    c.window(
        owner,
        d,
        Window {
            origin_us,
            period_us,
            on_us,
            value_offset,
            on_value,
        },
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_service_cancel(
    core: *mut Core,
    id: *const u8,
    owner: u32,
    now: u64,
) -> u32 {
    let c = admit!(core, id, owner, now);
    c.cancel_owner(owner)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_service_renew(
    core: *mut Core,
    id: *const u8,
    owner: u32,
    now: u64,
    ms: u32,
    out: Output<u64>,
) -> u32 {
    if !lease(ms) {
        return INVALID;
    }
    let c = admit!(core, id, owner, now);
    let Some(expiry) = c.extend_owner(owner, now, ms) else {
        return EXPIRED;
    };
    if let Some(out) = out {
        out.write(expiry);
    }
    OK
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_service_release(
    core: *mut Core,
    id: *const u8,
    owner: u32,
    now: u64,
) -> u32 {
    let c = admit!(core, id, owner, now);
    c.remove_owner(owner)
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_service_cleaning_handoff(
    core: *mut Core,
    id: *const u8,
    gicar: Option<&Descriptor>,
    now: u64,
) -> u32 {
    let Some(desc) = gicar else {
        return INVALID;
    };
    let c = admit!(core, id, BUTTON_OWNER, now);
    c.cleaning_handoff(desc, now)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_apply_service_request(
    core: *mut Core,
    id: *const u8,
    request: Option<&ServiceRequest>,
    now: u64,
    out: Output<u64>,
) -> u32 {
    let Some(r) = request else {
        return INVALID;
    };
    if core.is_null() || id.is_null() {
        return INVALID;
    }
    let mut discard = 0;
    let expiry = out.map_or(&mut discard, |v| v.write(0));
    // SAFETY: the session and request are immutable for this call,
    // while the caller exclusively lends its control owner.
    let Some(session) = (unsafe { name(&id, 64) }) else {
        return INVALID;
    };
    let core = unsafe { &mut *core };
    if !matches_id(&core.session.session_id, session) {
        return SESSION;
    }
    core.apply_service(r, now, expiry)
}
