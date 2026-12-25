//! Boot and status loans are scoped to the existing data-plane lock.
//! Host fixtures use their own isolated drive and link storage.
use super::{Owner, port, projection};
use crate::snapshots::PumpStatus;
#[cfg(not(target_arch = "xtensa"))]
use crate::snapshots::Signals;
use core::mem::MaybeUninit;

#[cfg_attr(
    not(target_arch = "xtensa"),
    unsafe(export_name = "coffee_drive_start_locked")
)]
pub(crate) unsafe extern "C" fn initialize_locked() {
    // SAFETY: initialization runs under the publication lock.
    unsafe {
        crate::machine_adapter::locked(|state| {
            port::readings::with_link(|link| state.pump.initialize(link))
        })
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_drive_init(owner: &mut Owner, link: &mut crate::snapshots::Link) {
    owner.initialize(link);
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) unsafe fn worker_created_locked(created: bool) -> bool {
    unsafe { crate::machine_adapter::locked(|state| state.pump.worker_created(created)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_drive_worker_created(owner: &mut Owner, created: bool) -> bool {
    owner.worker_created(created)
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_drive_observe_idle(
    owner: &mut Owner,
    input: &Signals,
    phase: u8,
    now: u64,
) -> bool {
    owner.observe_idle(input, phase, now)
}

#[cfg(any(target_arch = "xtensa", feature = "pump-api-host"))]
pub(super) unsafe fn status_locked(owner: &Owner, out: &mut MaybeUninit<PumpStatus>) {
    coffee_drive_status(owner, out);
    // SAFETY: projection has fully initialized the output. The same
    // lock covers the drive and the last published hardware reading.
    unsafe {
        port::readings::with_link(|link| out.assume_init_mut().link = *link);
    }
}
#[cfg_attr(not(target_arch = "xtensa"), unsafe(no_mangle))]
extern "C" fn coffee_drive_status(owner: &Owner, dest: &mut MaybeUninit<PumpStatus>) {
    projection::coffee_pump_status(&owner.drive, dest);
    // The full output has just been initialized by the common projection.
    let out = unsafe { dest.assume_init_mut() };
    out.flow_model_flow_valid = owner.model.flow_valid;
    out.flow_model_pressure_valid = owner.model.pressure_valid;
    out.flow_model_revision = owner.model_revision;
    out.flow_learning_state = owner.prior;
    out.flow_learning_completed_shot_id = owner.completed;
    out.flow_learning_completed_revision = owner.revision;
}
