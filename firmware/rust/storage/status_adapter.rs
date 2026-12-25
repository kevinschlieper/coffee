//! A caller-owned snapshot. Sample the queue drivers before and after the
//! data-plane critical section. No reference is kept after returning.
use super::{health_adapter, log_adapter, resource_adapter};
use crate::{display, inbox_adapter, snapshots::DataPlaneStatus, transport::capture::history};
use core::mem::MaybeUninit;

unsafe extern "C" {
    fn coffee_slot_lock(enter: bool);
    safe fn coffee_slot_clock() -> u64;
    safe fn coffee_status_shots() -> u32;
    safe fn coffee_status_telemetry() -> u32;
}

#[unsafe(no_mangle)]
extern "C" fn coffee_data_plane_status(out: Option<&mut MaybeUninit<DataPlaneStatus>>) -> bool {
    let Some(out) = out else {
        return false;
    };
    let history = history::snapshot();
    let shots = coffee_status_shots();
    // SAFETY: every owner is borrowed under the same lock. Only detached
    // fields reach the caller. Queue drivers and the clock run outside it.
    let status = unsafe {
        coffee_slot_lock(true);
        let status = crate::machine_adapter::locked(|state| {
            let status = out.write(state.status);
            let request = &state.recipes.status().request;
            status.native_request_valid = request.valid;
            status.native_request_requested_monotonic_us = request.requested_us;
            status.native_request_shot_id = request.shot_id;
            status
        });
        display::panel_status_locked(status);
        status.touch_events_overwritten = display::overwritten_locked();
        resource_adapter::snapshot_locked(status);
        health_adapter::snapshot_locked(status);
        inbox_adapter::snapshot_locked(status);
        log_adapter::snapshot_locked(status);
        coffee_slot_lock(false);
        status
    };
    (
        status.storage_queue_depth,
        status.storage_queue_high_water,
        status.storage_dropped_records,
    ) = history;
    status.shot_queue_depth = shots;
    status.display_sampled_at_us = coffee_slot_clock();
    status.telemetry_queue_depth = coffee_status_telemetry();
    true
}
