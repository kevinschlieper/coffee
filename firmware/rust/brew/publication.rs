//! A live projection gets a coherent drive snapshot, then calculates
//! outside the lock. Commit checks the stop run again under the lock.
#![forbid(unsafe_code)]
#[cfg(any(
    target_arch = "xtensa",
    all(feature = "machine-events-host", feature = "pump-host")
))]
use crate::snapshots::{MachineSnapshot, ThermalReading};
use crate::{machine_adapter::Machine, snapshots::Signals};
#[cfg(any(
    target_arch = "xtensa",
    feature = "machine-host",
    feature = "timer-probe-host"
))]
use crate::{
    pressure::Status as Pressure,
    recorder::constants::{LIVE_MACHINE, LIVE_TAIL, PRESSURE_CAPACITY, SCALE_CAPACITY},
    snapshots::{Backlog, Cycle, DriveTelemetry, Live, StopInput, StopRun, StopSample},
};

#[cfg(any(
    target_arch = "xtensa",
    feature = "machine-host",
    feature = "timer-probe-host"
))]
impl Machine {
    pub(crate) fn project_drive(
        &self,
        cycle: &Cycle,
        live: &Live,
        input: &Signals,
        at: u64,
        out: &mut DriveTelemetry,
    ) {
        let mut run = self.readings.drive_run();
        run.observing = cycle.run.run_active;
        run.observed_generation = cycle.run.run_generation;
        run.observed_epoch = cycle.run.lifecycle_epoch;
        run.native_timer = cycle.native_shot_timer_owned;
        run.at = at;
        self.pump.telemetry(&self.recipes, live, input, &run, out);
    }

    pub(crate) fn commit_live(
        &mut self,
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
        let status = &mut self.status;
        let mut changes = self.readings.publish(
            &mut status.shot_live,
            input,
            live,
            at,
            pressure,
            scale,
            stopped,
            &drive.stop,
            drive.complete != 0,
        );
        status.scale_pending_capacity = SCALE_CAPACITY as u32;
        status.scale_pending_depth = backlog.scale_depth;
        status.scale_pending_high_water = backlog.scale_high_water;
        status.scale_pending_dropped = backlog.scale_dropped;
        status.pressure_pending_capacity = PRESSURE_CAPACITY as u32;
        status.pressure_pending_depth = backlog.pressure_depth;
        status.pressure_pending_high_water = backlog.pressure_high_water;
        status.pressure_pending_dropped = backlog.pressure_dropped;
        if let Some(sample) = prepared {
            self.readings.cache.publish(
                sample,
                run.run_generation,
                run.lifecycle_epoch,
                sampled,
                &mut changes,
            );
        }
        if input.timer_state == super::input::CLEANING
            || (drive.shot_active == 0 && live.phase != LIVE_MACHINE)
        {
            self.recipes.clear_live();
        }
        changes.observation_changed != 0
            || (changes.scale_changed != 0 && matches!(live.phase, LIVE_MACHINE | LIVE_TAIL))
    }
}
#[cfg(any(
    target_arch = "xtensa",
    all(feature = "machine-events-host", feature = "pump-host")
))]
impl Machine {
    pub(crate) fn commit_machine(
        &mut self,
        snapshot: &mut MachineSnapshot,
        input: &Signals,
        powered: u64,
    ) -> bool {
        snapshot.shot_history_revision = self.snapshot.shot_history_revision;
        self.snapshot = *snapshot;
        self.readings.input = *input;
        self.readings.powered_at_us = powered;
        self.pump.steam(snapshot.steam_mode)
    }

    pub(crate) fn thermal(&self, input: &mut ThermalReading) {
        input.pending = self.recipes.status().recording_pending;
        let flow = self.readings.cache.flow(input.at_us);
        input.output_valid = flow.is_some() as u8;
        if let Some((value, received)) = flow {
            input.output_flow = value;
            input.output_us = received;
        }
    }
}
