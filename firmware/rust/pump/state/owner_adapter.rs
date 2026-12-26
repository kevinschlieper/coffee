//! Boot and status loans are scoped to the existing data-plane lock.
//! Host fixtures use their own isolated drive and link storage.
#[cfg(not(target_arch = "xtensa"))]
use super::{Id, Settings, State};
use super::{Owner, projection};
use crate::pump::readings_adapter as readings;
use crate::snapshots::PumpStatus;
#[cfg(not(target_arch = "xtensa"))]
use crate::snapshots::{DriveView, Inlet, Preinfusion as ShotPreinfusion, Signals};
use core::mem::MaybeUninit;

#[cfg_attr(
    not(target_arch = "xtensa"),
    unsafe(export_name = "coffee_drive_start_locked")
)]
pub(crate) unsafe extern "C" fn initialize_locked() {
    // SAFETY: initialization runs under the publication lock.
    unsafe {
        crate::machine_adapter::locked(|state| {
            readings::with_link(|link| state.pump.initialize(link))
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
    let status = blank(out);
    projection::status(owner, status);
    // SAFETY: the same lock covers the drive and hardware reading.
    unsafe { readings::with_link(|link| status.link = *link) }
}

fn blank(out: &mut MaybeUninit<PumpStatus>) -> &mut PumpStatus {
    // SAFETY: the projection contains numbers and byte arrays only. Clear
    // all fields in the caller's slot before appending model and link data.
    unsafe {
        out.as_mut_ptr().write_bytes(0, 1);
        out.assume_init_mut()
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_drive_status(owner: &Owner, dest: &mut MaybeUninit<PumpStatus>) {
    projection::status(owner, blank(dest));
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_pump_status(s: &State, dest: &mut MaybeUninit<PumpStatus>) {
    projection::drive(s, blank(dest));
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_pump_view(
    s: &State,
    view: Option<&mut MaybeUninit<DriveView>>,
    id: Option<&mut MaybeUninit<Id>>,
    pre: Option<&mut MaybeUninit<ShotPreinfusion>>,
    inlet: Option<&mut MaybeUninit<Inlet>>,
    settings: Option<&mut MaybeUninit<Settings>>,
) {
    if let Some(view) = view {
        view.write(DriveView {
            desired_generation: s.desired_generation,
            flow_revision: s.flow_revision,
            shot_active: s.shot_active,
            preinfusion_enabled: s.preinfusion.enabled,
            idle_control: (s.idle_request_valid != 0 || s.idle_apply_pending != 0) as u8,
            idle_apply_pending: s.idle_apply_pending,
            interface_busy: (s.interface_request_pending != 0 || s.interface_request_active != 0)
                as u8,
            active_override: s.active_override,
            reset_once: s.reset_once,
            desired_valid: s.desired_valid,
            desired_percent: s.desired_percent,
            steam_ready: s.steam_ready() as u8,
        });
    }
    if let Some(id) = id {
        id.write(s.shot_id);
    }
    if let Some(pre) = pre {
        pre.write(s.preinfusion.projection());
    }
    if let Some(inlet) = inlet {
        inlet.write(projection::inlet_view(s));
    }
    if let Some(settings) = settings {
        settings.write(s.flow_settings);
    }
}
