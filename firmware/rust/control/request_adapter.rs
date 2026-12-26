//! Borrow VM bytes only for synchronous preparation and injection.
//! Any operation that may wait receives detached commands and digests.
use super::{
    requests::{self, Error, Request, Result},
    *,
};

unsafe extern "C" {
    fn coffee_control_hash(
        prefix: &[u8; 9],
        meta: *const u8,
        m: usize,
        bytes: *const u8,
        n: usize,
        out: &mut [u8; 32],
    ) -> bool;
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    fn coffee_data_plane_pump_strength_auto_stop_admit(
        shot: &[u8; 33],
        owner: u32,
        run: u32,
        epoch: u32,
        now: u64,
    ) -> bool;
}

pub(super) use crate::transport::receipt_adapter::{owned, settled};
pub(super) use crate::transport::tx_adapter::transmit;

pub(super) fn hash(prefix: &[u8; 9], meta: &[u8], payload: &[u8], out: &mut [u8; 32]) -> bool {
    // SAFETY: the digest driver reads these exact lengths synchronously.
    unsafe {
        coffee_control_hash(
            prefix,
            meta.as_ptr(),
            meta.len(),
            payload.as_ptr(),
            payload.len(),
            out,
        )
    }
}
pub(super) fn admit(r: &ServiceRequest, now: u64) -> bool {
    // The decoder already owns the full, terminated identifier. The pump
    // compares it synchronously and retains only the stop generation.
    let shot = &r.auto_stop_shot_id;
    if shot[0] == 0 || !shot.contains(&0) {
        return false;
    }
    #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
    return crate::pump::state::commands::admit(
        shot,
        r.owner_id,
        r.auto_stop_run_generation,
        r.auto_stop_lifecycle_epoch,
        now,
    );
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    unsafe {
        coffee_data_plane_pump_strength_auto_stop_admit(
            shot,
            r.owner_id,
            r.auto_stop_run_generation,
            r.auto_stop_lifecycle_epoch,
            now,
        )
    }
}

fn code(result: Result) -> Error {
    result.err().unwrap_or(Error::Ok)
}

// Input names may come from short C strings in host traces. The target
// already terminates every fixed-width input in copy_text_arg.
unsafe fn session(p: &*const u8) -> Result<&[u8]> {
    unsafe { name(p, 64) }.ok_or(Error::Stale)
}
// The caller supplies the initialized span for this call. The pointer
// argument stays borrowed until injection consumes it.
unsafe fn bytes(input: &*const u8, len: usize) -> Result<&[u8]> {
    let p = *input;
    if len == 0 {
        return Ok(&[]);
    }
    if p.is_null() || len > isize::MAX as usize {
        return Err(Error::Digest);
    }
    Ok(unsafe { core::slice::from_raw_parts(p, len) })
}

#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
#[repr(C)]
struct Open<'a> {
    session: &'a crate::client::Session,
    runtime: &'a crate::client::Id,
    profile: &'a crate::client::Id,
    lease_ms: u32,
    service: bool,
}
#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_uart_control_open_native(input: &Open, out: &mut u32) -> Error {
    code(requests::open(
        input.session,
        input.runtime,
        input.profile,
        input.lease_ms,
        input.service,
        out,
    ))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_uart_control_prepare_plan(
    expected: u32,
    payload: *const u8,
    n: usize,
    plan: &mut MaybeUninit<Plan>,
    out: &mut MaybeUninit<[u8; 32]>,
) -> Error {
    let Some(data) = (unsafe { buffer_adapter::decode_plan(&payload, n, plan) }) else {
        return Error::Request;
    };
    code(requests::digest(
        requests::PUBLISH,
        &expected.to_le_bytes(),
        data,
        out.write([0; 32]),
    ))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_uart_control_prepare_service(
    payload: *const u8,
    n: usize,
    request: &mut MaybeUninit<ServiceRequest>,
    out: &mut MaybeUninit<[u8; 32]>,
) -> Error {
    let Some(data) = (unsafe { buffer_adapter::decode_service(&payload, n, request) }) else {
        return Error::Request;
    };
    code(requests::digest(
        requests::SERVICE,
        &[],
        data,
        out.write([0; 32]),
    ))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_uart_control_publish_native(
    name: *const u8,
    expected: u32,
    id: u32,
    plan: &Plan,
    hash: &[u8; 32],
    out: &mut RequestReceipt,
) -> Error {
    code(
        unsafe { session(&name) }
            .and_then(|session| Request { session, id, out }.publish(expected, plan, hash)),
    )
}
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_uart_control_service_native(
    name: *const u8,
    id: u32,
    r: &ServiceRequest,
    hash: &[u8; 32],
    out: &mut RequestReceipt,
) -> Error {
    code(
        unsafe { session(&name) }.and_then(|session| Request { session, id, out }.service(r, hash)),
    )
}
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_uart_control_inject_native(
    name: *const u8,
    d: u32,
    p: *const u8,
    len: usize,
    id: u32,
    ms: u32,
    out: &mut RequestReceipt,
) -> Error {
    if len > 64 {
        return Error::Request;
    }
    code(
        unsafe { session(&name) }.and_then(|session| {
            Request { session, id, out }.inject(d, unsafe { bytes(&p, len) }?, ms)
        }),
    )
}
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_uart_control_renew_native(
    name: *const u8,
    id: u32,
    ms: u32,
    out: &mut RequestReceipt,
) -> Error {
    code(unsafe { session(&name) }.and_then(|session| Request { session, id, out }.renew(ms)))
}
#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_uart_control_close_native(
    name: *const u8,
    id: u32,
    out: &mut RequestReceipt,
) -> Error {
    code(unsafe { session(&name) }.and_then(|session| Request { session, id, out }.close()))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_uart_control_receipt_native(
    name: *const u8,
    id: u32,
    out: &mut RequestReceipt,
) -> Error {
    code(unsafe { session(&name) }.and_then(|session| Request { session, id, out }.receipt()))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_uart_control_status_native(
    name: *const u8,
    out: &mut MaybeUninit<runtime::Status>,
) -> Error {
    code(unsafe { session(&name) }.and_then(|session| requests::status(session, out)))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_uart_control_poll_native(
    name: *const u8,
    limit: u8,
    out: &mut MaybeUninit<Poll>,
) -> Error {
    code(unsafe { session(&name) }.and_then(|session| requests::poll(session, limit, out)))
}
#[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
#[unsafe(no_mangle)]
extern "C" fn coffee_uart_control_auto_stop_cancel(owner: u32) -> bool {
    requests::cancel_stop(owner)
}
