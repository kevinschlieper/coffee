//! Take the BLE owner lock after the driver has detached its result.
#[cfg(not(target_arch = "xtensa"))]
use super::MaybeUninit;
#[cfg(not(target_arch = "xtensa"))]
use super::locked;
#[cfg(not(target_arch = "xtensa"))]
use crate::scale::probe::Probe;
#[cfg(any(not(target_arch = "xtensa"), feature = "ble-diagnostics"))]
use crate::scale::probe::ReadResult;

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_probe_busy_locked() -> bool {
    unsafe { locked(|o| o.probe.busy() || o.readback.pending()) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_probe_request_locked(
    kind: u32,
    available: bool,
    id: &mut u32,
) -> bool {
    unsafe {
        locked(|o| {
            o.probe_request(kind, available).is_some_and(|next| {
                *id = next;
                true
            })
        })
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_probe_commit_locked(kind: u32, id: u32) {
    unsafe { locked(|o| o.probe_commit(kind, id)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_probe_start_locked(
    kind: u32,
    id: u32,
    available: bool,
    error: i32,
    connection: &mut u16,
    generation: &mut u32,
) -> bool {
    unsafe {
        locked(|o| {
            o.probe_start(kind, id, available, error).is_some_and(|v| {
                *connection = v.handle;
                *generation = v.generation;
                true
            })
        })
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_probe_reject_locked(id: u32, error: i32) {
    unsafe { locked(|o| o.probe.reject(id, error)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_probe_snapshot_locked(
    out: &mut MaybeUninit<Probe>,
    mtu: &mut MaybeUninit<u16>,
    cccd: &mut MaybeUninit<u16>,
) {
    unsafe {
        locked(|o| {
            out.write(o.probe);
            mtu.write(o.probe_mtu);
            cccd.write(o.probe_cccd);
        })
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_probe_generation_locked(id: u32, connection: u16) -> u32 {
    unsafe { locked(|o| o.probe.generation(id, connection)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_probe_matches_locked(
    kind: u32,
    id: u32,
    connection: u16,
    generation: u32,
) -> bool {
    unsafe { locked(|o| o.probe_event(kind, id, connection, generation)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_probe_finish_locked(
    id: u32,
    connection: u16,
    generation: u32,
    status: i32,
    value: u16,
) -> bool {
    unsafe { locked(|o| o.probe.finish(id, connection, generation, status, value)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_probe_descriptor_locked(
    id: u32,
    connection: u16,
    generation: u32,
    handle: u16,
) {
    unsafe { locked(|o| o.probe_descriptor(id, connection, generation, handle)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_readback_begin_locked(connection: u16, descriptor: u16) -> u32 {
    unsafe { locked(|o| o.begin_readback(connection, descriptor)) }
}

#[cfg(any(not(target_arch = "xtensa"), feature = "ble-diagnostics"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_readback_reply(
    generation: u32,
    result: Option<&ReadResult>,
    attribute: bool,
) {
    // A callback without a status cannot complete an outstanding read.
    if let Some(result) = result {
        unsafe {
            super::diagnostic(|radio| {
                radio
                    .lifecycle
                    .read_result(generation, *result, attribute, false)
            })
        }
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_readback_result_locked(
    generation: u32,
    result: &ReadResult,
    attribute: bool,
    submission: bool,
) {
    unsafe { locked(|o| o.read_result(generation, *result, attribute, submission)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_readback_snapshot_locked(out: &mut MaybeUninit<ReadResult>) {
    out.write(unsafe { locked(|o| o.readback.result) });
}
