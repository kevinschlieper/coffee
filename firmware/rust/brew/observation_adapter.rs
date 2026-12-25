//! Detached observations of the machine. The epoch hint remains a separate
//! atomic so a reader can test it without touching the publication.
use super::observations::Observations;
use crate::snapshots::{Live, Signals, Snapshot};
#[cfg(not(target_arch = "xtensa"))]
use crate::{
    pressure::Status as Pressure,
    snapshots::{Changes, DriveRun, DriveStop, DriveTelemetry, StopInput, StopRun, StopSample},
};
#[cfg(not(target_arch = "xtensa"))]
use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicU32, Ordering};

// Only the epoch may be inspected before taking the data-plane lock.
// The reader validates the run again under lock before clearing its history.
pub(super) static EPOCH: AtomicU32 = AtomicU32::new(0);

#[cfg_attr(not(target_arch = "xtensa"), unsafe(no_mangle))]
pub(crate) extern "C" fn coffee_observation_changed(epoch: u32) -> bool {
    EPOCH.load(Ordering::Acquire) != epoch
}

#[cfg(all(not(target_arch = "xtensa"), feature = "workspace-host"))]
mod replay {
    use crate::brew::stop;
    use crate::snapshots::StopInput;
    #[unsafe(no_mangle)]
    extern "C" fn coffee_data_plane_stop_input_run_begin(generation: u32, at: u64, cutoff: u32) {
        stop::begin(generation, at, cutoff);
    }
    #[unsafe(no_mangle)]
    extern "C" fn coffee_data_plane_stop_input_run_invalidate(generation: u32) {
        stop::invalidate(generation, stop::Boundary::Transport);
    }
    #[unsafe(no_mangle)]
    extern "C" fn coffee_data_plane_stop_input_snapshot(
        generation: u32,
        out: Option<&mut StopInput>,
    ) -> bool {
        out.is_some_and(|dest| stop::read(generation, dest))
    }
}
#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
pub(crate) mod read {
    use crate::pump::state::Access;
    use crate::snapshots::{Completed, MachineSnapshot};
    use core::mem::MaybeUninit;

    #[unsafe(no_mangle)]
    extern "C" fn coffee_data_plane_stop_learning_completion(
        sequence: u32,
        out: Option<&mut MaybeUninit<Completed>>,
    ) -> bool {
        let Some(out) = out.filter(|_| sequence != 0) else {
            return false;
        };
        let row = out.write(Access::enter().view().status.shot_live.completed);
        row.available != 0 && row.sequence == sequence
    }

    #[inline(never)]
    #[unsafe(no_mangle)]
    pub(crate) extern "C" fn coffee_data_plane_snapshot(out: Option<&mut MachineSnapshot>) -> bool {
        let Some(out) = out else {
            return false;
        };
        {
            let guard = Access::enter();
            *out = guard.view().snapshot;
            // SAFETY: target settings and orientation use the same lock.
            unsafe {
                (out.target_temperature_c, out.steam_target_temperature_c, _) =
                    crate::job_adapter::targets_locked();
                crate::display::rotation_machine_locked(out);
            }
        }
        // Keep the age paired with precisely the copy made above, even
        // when another observation arrives during the clock read.
        out.refresh(crate::client_adapter::workspace::clock());
        true
    }

    #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
    pub(crate) fn brew_input(out: &mut super::Signals) -> bool {
        *out = Access::enter().view().readings.signals();
        true
    }

    #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
    pub(crate) fn brew_request_snapshot(out: &mut crate::snapshots::Request) {
        *out = Access::enter().view().recipes.status().request;
    }

    #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
    #[inline(never)]
    #[cfg_attr(
        not(target_arch = "xtensa"),
        unsafe(export_name = "coffee_data_plane_brew_runtime_snapshot")
    )]
    pub(crate) extern "C" fn brew_runtime_snapshot(out: &mut super::Snapshot) -> bool {
        *out = super::Snapshot::EMPTY;
        let guard = Access::enter();
        let m = guard.view();
        super::coffee_observe_projection(&m.readings, &m.status.shot_live, out);
        out.runtime_id = *crate::identity_adapter::for_brew(&guard).runtime();
        // SAFETY: the corrections slot shares the lock with this publication.
        out.temperature_learning = unsafe { crate::storage::learning_locked() };
        m.recipes.project(out);
        m.pump.project(out);
        true
    }
}

#[cfg(any(
    target_arch = "xtensa",
    all(feature = "machine-events-host", feature = "pump-host")
))]
impl Observations {
    // SAFETY: callers hold the machine lock for the entire commit.
    pub(crate) unsafe fn publish_cursor(&mut self) {
        unsafe { crate::transport::capture::events_adapter::counters_locked(&mut self.input) }
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
// SAFETY: telemetry holds the data-plane lock across publication.
unsafe extern "C" fn coffee_observe_input(
    owner: &mut Observations,
    input: Option<&Signals>,
    powered_at_us: u64,
) {
    if let Some(input) = input {
        owner.input = *input;
        // Publish the cursor with this observation, including the frame
        // just decoded. A new run must not consume the previous run's edge.
        #[cfg(any(target_arch = "xtensa", feature = "machine-events-host"))]
        unsafe {
            crate::transport::capture::events_adapter::counters_locked(&mut owner.input)
        };
        owner.powered_at_us = powered_at_us;
    } else {
        owner.reset_input();
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_observe_signals(owner: &Observations, out: &mut MaybeUninit<Signals>) {
    out.write(owner.signals());
}

#[cfg_attr(not(target_arch = "xtensa"), unsafe(no_mangle))]
extern "C" fn coffee_observe_projection(owner: &Observations, live: &Live, view: &mut Snapshot) {
    view.input = owner.input;
    view.machine_powered_at_us = owner.powered_at_us;
    view.shot_live = *live;
    view.pump_measurements = owner.pump;
    view.stop_input_run_generation = owner.cache.run_generation;
    view.stop_input_lifecycle_epoch = owner.cache.lifecycle_epoch;
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_observe_drive(owner: &Observations, run: &mut DriveRun) {
    *run = owner.drive_run();
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_observe_live(
    owner: &mut Observations,
    previous: &mut Live,
    input: &Signals,
    live: &Live,
    at: u64,
    pressure: &Pressure,
    scale: &StopSample,
    stopped: bool,
    stop: &DriveStop,
    complete: bool,
    changes: &mut Changes,
) {
    *changes = owner.publish(
        previous, input, live, at, pressure, scale, stopped, stop, complete,
    );
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_observe_begin(
    owner: &mut Observations,
    generation: u32,
    at: u64,
    cutoff: u32,
) -> u32 {
    let epoch = owner.cache.begin(generation, at, cutoff);
    EPOCH.store(epoch, Ordering::Release);
    epoch
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_observe_invalidate(owner: &mut Observations, generation: u32) -> u32 {
    let epoch = owner.cache.invalidate(generation, true);
    if epoch != 0 {
        EPOCH.store(epoch, Ordering::Release);
    }
    epoch
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_observe_run(owner: &Observations, out: &mut StopRun) {
    *out = owner.cache.run();
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_observe_prepare(
    out: &mut MaybeUninit<StopInput>,
    run: &StopRun,
    input: &Signals,
    live: &Live,
    target: &DriveTelemetry,
    scale: &StopSample,
) -> bool {
    // All fields are fixed arrays of numbers. Initialize directly in the
    // telemetry workspace, including padding and absent optional samples.
    let sample = unsafe {
        out.as_mut_ptr().write_bytes(0, 1);
        out.assume_init_mut()
    };
    sample.prepare(run, input, live, target, scale)
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_observe_publish(
    owner: &mut Observations,
    prepared: Option<&mut StopInput>,
    generation: u32,
    epoch: u32,
    sampled: u64,
    changes: &mut Changes,
) {
    if let Some(prepared) = prepared {
        owner
            .cache
            .publish(prepared, generation, epoch, sampled, changes);
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_observe_stop(
    owner: &Observations,
    generation: u32,
    out: Option<&mut MaybeUninit<StopInput>>,
) -> bool {
    let (Some(row), Some(out)) = (owner.cache.read(generation), out) else {
        return false;
    };
    out.write(*row);
    true
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_observe_flow(
    owner: &Observations,
    now: u64,
    flow: &mut MaybeUninit<i32>,
    received: &mut MaybeUninit<u64>,
) -> bool {
    let Some((value, at)) = owner.cache.flow(now) else {
        return false;
    };
    flow.write(value);
    received.write(at);
    true
}
