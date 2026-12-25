//! Locked calls from the data plane. The epoch hint remains a separate
//! atomic so a reader can test it without touching the publication.
use super::observations::Observations;
use crate::snapshots::{Completed, Live, Request, Signals, Snapshot, StopInput};
#[cfg(not(target_arch = "xtensa"))]
use crate::{
    pressure::Status as Pressure,
    snapshots::{Changes, DriveRun, DriveStop, DriveTelemetry, StopRun, StopSample},
};
use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicU32, Ordering};

use crate::machine_adapter::locked;
use crate::snapshots::MachineSnapshot;
#[cfg(not(target_arch = "xtensa"))]
use crate::snapshots::{Backlog, Cycle, Inlet, ThermalReading};

// Only the epoch may be inspected before taking the data-plane lock.
// The reader validates the run again under lock before clearing its history.
static EPOCH: AtomicU32 = AtomicU32::new(0);

#[cfg_attr(not(target_arch = "xtensa"), unsafe(no_mangle))]
pub(crate) extern "C" fn coffee_observation_changed(epoch: u32) -> bool {
    EPOCH.load(Ordering::Acquire) != epoch
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_run_begin_locked(generation: u32, at: u64, cutoff: u32) {
    let epoch = unsafe { locked(|m| m.readings.cache.begin(generation, at, cutoff)) };
    EPOCH.store(epoch, Ordering::Release);
}
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_run_invalidate_locked(generation: u32) -> bool {
    let epoch = unsafe { locked(|m| m.readings.cache.invalidate(generation)) };
    if epoch == 0 {
        return false;
    }
    EPOCH.store(epoch, Ordering::Release);
    true
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_run_copy_locked(out: &mut MaybeUninit<StopRun>) {
    unsafe {
        locked(|m| {
            out.write(m.readings.cache.run());
        })
    };
}
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_stop_copy_locked(
    generation: u32,
    out: &mut MaybeUninit<StopInput>,
) -> bool {
    unsafe {
        locked(|m| {
            let Some(row) = m.readings.cache.read(generation) else {
                return false;
            };
            out.write(*row);
            true
        })
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_completion_locked(
    sequence: u32,
    out: &mut MaybeUninit<Completed>,
) -> bool {
    unsafe {
        locked(|m| {
            let summary = out.write(m.status.shot_live.completed);
            summary.available != 0 && summary.sequence == sequence
        })
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_signals_locked(out: &mut MaybeUninit<Signals>) {
    unsafe {
        locked(|m| {
            out.write(m.readings.signals());
        })
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_request_locked(out: &mut MaybeUninit<Request>) {
    unsafe {
        locked(|m| {
            out.write(m.recipes.status().request);
        })
    }
}

#[unsafe(no_mangle)]
extern "C" fn coffee_machine_refresh(out: &mut MachineSnapshot, at: u64) {
    out.refresh(at);
}
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_machine_locked(out: &mut MaybeUninit<MachineSnapshot>) {
    unsafe {
        locked(|m| {
            out.write(m.snapshot);
        })
    };
}
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_live_phase_locked() -> u8 {
    unsafe { locked(|m| m.status.shot_live.phase) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_brew_snapshot_locked(out: &mut Snapshot) {
    unsafe {
        locked(|m| {
            coffee_observe_projection(&m.readings, &m.status.shot_live, out);
            out.runtime_id = crate::identity_adapter::runtime_locked();
            out.temperature_learning = crate::storage::learning_locked();
            m.recipes.project(out);
            m.pump.project(out);
        })
    }
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_drive_project_locked(
    cycle: &Cycle,
    live: &Live,
    input: &Signals,
    at: u64,
    out: &mut DriveTelemetry,
) {
    unsafe { locked(|m| m.project_drive(cycle, live, input, at, out)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_commit_live_locked(
    input: &Signals,
    live: &Live,
    at: u64,
    pressure: &Pressure,
    scale: &StopSample,
    stopped: bool,
    drive: &DriveTelemetry,
    backlog: &Backlog,
    prepared: Option<&mut StopInput>,
    run: &StopRun,
    sampled: u64,
) -> bool {
    unsafe {
        locked(|m| {
            m.commit_live(
                input, live, at, pressure, scale, stopped, drive, backlog, prepared, run, sampled,
            )
        })
    }
}

#[cfg(any(target_arch = "xtensa", feature = "machine-events-host"))]
impl Observations {
    // SAFETY: callers hold the machine lock for the entire commit.
    pub(crate) unsafe fn publish_cursor(&mut self) {
        unsafe { crate::transport::capture::events_adapter::counters_locked(&mut self.input) }
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_commit_snapshot_locked(
    snapshot: &mut MachineSnapshot,
    input: &Signals,
    powered: u64,
) -> bool {
    unsafe {
        locked(|m| {
            let reset = m.commit_machine(snapshot, input, powered);
            #[cfg(any(target_arch = "xtensa", feature = "machine-events-host"))]
            m.readings.publish_cursor();
            reset
        })
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_thermal_input_locked(
    flow: &mut MaybeUninit<Inlet>,
    input: &mut ThermalReading,
) {
    unsafe {
        locked(|m| {
            m.pump.inlet(flow);
            m.thermal(input);
        })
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
    let epoch = owner.cache.invalidate(generation);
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
