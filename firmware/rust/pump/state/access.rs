//! Synchronous guard of the private machine publication. The platform
//! supplies only the lock. No borrow survives the guard or crosses a wait.
#[cfg(any(
    target_arch = "xtensa",
    feature = "pump-host",
    feature = "lifecycle-host"
))]
use super::Id;
#[cfg(any(target_arch = "xtensa", feature = "dimmer-host", feature = "pump-host"))]
use super::owner;
use crate::brew::recipes::Recipes;
use crate::machine_adapter::{self, Machine};
#[cfg(any(target_arch = "xtensa", feature = "pump-host"))]
use crate::snapshots::Recipe;
#[cfg(all(
    feature = "pump-host",
    not(any(target_arch = "xtensa", feature = "machine-host"))
))]
use crate::snapshots::TraceEntry;
#[cfg(any(target_arch = "xtensa", feature = "dimmer-host", feature = "pump-host"))]
use crate::{brew::observations::Observations, snapshots::Live};
#[cfg(any(target_arch = "xtensa", feature = "pump-api-host"))]
use core::mem::MaybeUninit;

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(super) use crate::boot_adapter::notify_pump;

// Only this module can construct the task-local guard. It carries no
// machine pointer. The publication adapter borrows the guard itself.
pub(crate) struct Access(core::marker::PhantomData<*mut ()>);

unsafe extern "C" {
    fn coffee_brew_enter();
    fn coffee_brew_leave();
}

#[cfg(any(target_arch = "xtensa", feature = "pump-host"))]
unsafe extern "C" {
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    pub(super) safe fn coffee_uart_control_auto_stop_cancel(owner: u32) -> bool;
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    #[link_name = "coffee_data_plane_pump_strength_startup_notify"]
    pub(super) safe fn notify_pump();
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    pub(super) safe fn coffee_brew_trace(at: u64, shot: &Id, entry: &TraceEntry);
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    pub(super) safe fn coffee_uart_preinfusion_update(
        shot: &Id,
        generation: u32,
        active: bool,
        enabled: bool,
    ) -> bool;
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(super) use crate::control::cancel_stop as coffee_uart_control_auto_stop_cancel;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(super) use crate::recorder::mail::trace as coffee_brew_trace;

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(super) use crate::control::update_preinfusion as coffee_uart_preinfusion_update;

impl Access {
    #[cfg(any(target_arch = "xtensa", feature = "event-host"))]
    pub(crate) fn drive(&self) -> &super::State {
        &self.view().pump.drive
    }

    #[cfg(any(target_arch = "xtensa", feature = "pump-api-host"))]
    pub(super) fn pending_interface(&mut self) {
        // SAFETY: the same lock protects the link and its pending command.
        unsafe { crate::pump::readings_adapter::pending_locked() }
    }

    #[cfg(any(target_arch = "xtensa", feature = "pump-api-host"))]
    pub(super) fn pump_status(&self, out: &mut MaybeUninit<crate::snapshots::PumpStatus>) {
        unsafe { super::owner_adapter::status_locked(&self.view().pump, out) };
    }

    #[cfg(any(
        target_arch = "xtensa",
        feature = "pump-host",
        feature = "event-host",
        feature = "lifecycle-host"
    ))]
    pub(crate) fn view(&self) -> &Machine {
        machine_adapter::view(self)
    }

    fn edit(&mut self) -> &mut Machine {
        // SAFETY: private to this guard. Hand out only the fields needed for each operation.
        unsafe { machine_adapter::edit(self) }
    }

    #[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
    pub(crate) fn bind_identity(&mut self, input: [&[u8]; 4]) -> bool {
        // SAFETY: this exclusive guard also protects learning and identity.
        unsafe { crate::identity_adapter::bind_locked(&mut self.edit().pump, input) }
    }

    #[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
    pub(crate) fn readings(&mut self) -> &mut crate::brew::observations::Observations {
        &mut self.edit().readings
    }

    pub(crate) fn enter() -> Self {
        // SAFETY: the platform grants exclusive non-reentrant access.
        // No driver can acquire another machine loan until Drop.
        unsafe {
            coffee_brew_enter();
            Self(core::marker::PhantomData)
        }
    }

    #[cfg(any(target_arch = "xtensa", feature = "event-host"))]
    pub(crate) fn counters(&mut self, high: u32, dropped: u32, generation: u32) {
        let status = &mut self.edit().status;
        status.shot_queue_high_water = high;
        status.shot_queue_dropped = dropped;
        status.shot_loss_generation = generation;
    }

    #[cfg(any(target_arch = "xtensa", feature = "event-host"))]
    pub(crate) fn lost(&mut self, kind: u8, at: u64) {
        let status = &mut self.edit().status;
        status.shot_queue_last_drop_event = kind;
        status.shot_queue_last_drop_us = at;
    }

    #[cfg(any(target_arch = "xtensa", feature = "delivery-host"))]
    pub(crate) fn history(&mut self, revision: u32) {
        let state = self.edit();
        state.status.shot_history_revision = revision;
        state.snapshot.shot_history_revision = revision;
    }

    #[cfg(any(target_arch = "xtensa", feature = "record-host"))]
    pub(crate) fn record_parts(&mut self) -> (&mut Recipes, &mut crate::snapshots::DriveStop) {
        // The stop fence and recipe owner are disjoint, under the same lock.
        let state = self.edit();
        (&mut state.recipes, &mut state.pump.stop)
    }

    #[cfg(any(target_arch = "xtensa", feature = "record-host"))]
    pub(crate) fn recipes(&mut self) -> &mut Recipes {
        &mut self.edit().recipes
    }

    #[cfg(any(target_arch = "xtensa", feature = "lifecycle-host"))]
    pub(crate) fn shot_id(&self) -> Id {
        self.view().pump.drive.shot_id
    }

    #[cfg(any(target_arch = "xtensa", feature = "dimmer-host", feature = "pump-host"))]
    pub(super) fn parts(&mut self) -> (&mut owner::Owner, &mut Recipes, &Live, &Observations) {
        let state = self.edit();
        (
            &mut state.pump,
            &mut state.recipes,
            &state.status.shot_live,
            &state.readings,
        )
    }

    #[cfg(any(target_arch = "xtensa", feature = "pump-host"))]
    pub(super) fn identity(&self) -> (&[u8; 65], Option<&Recipe>) {
        (
            crate::identity_adapter::for_brew(self).runtime(),
            self.view().recipes.active_recipe(),
        )
    }

    #[cfg(any(target_arch = "xtensa", feature = "pump-host"))]
    pub(super) fn busy(&self) -> bool {
        self.view().pump.drive.shot_active != 0
    }
}

impl Drop for Access {
    fn drop(&mut self) {
        unsafe { coffee_brew_leave() };
    }
}

#[cfg(any(
    target_arch = "xtensa",
    feature = "machine-host",
    feature = "timer-probe-host"
))]
mod publication {
    use super::Access;
    use crate::pump::readings_adapter as readings;
    use crate::snapshots::{
        Backlog, Cycle, DriveTelemetry, Live, PressureStatus, Signals, StopInput, StopRun,
        StopSample,
    };

    impl Access {
        pub(crate) fn sample_drive(
            &self,
            cycle: &Cycle,
            live: &Live,
            input: &Signals,
            at: u64,
            pressure: &mut PressureStatus,
            out: &mut DriveTelemetry,
        ) {
            // SAFETY: the guard protects both publications. Only detached
            // values are returned to telemetry for the unlocked calculation.
            unsafe {
                readings::read_pressure(pressure);
                self.view().project_drive(cycle, live, input, at, out);
            }
        }

        pub(crate) fn commit_live(
            &mut self,
            input: &Signals,
            live: &Live,
            at: u64,
            pressure: &PressureStatus,
            scale: &StopSample,
            stopped: bool,
            drive: &DriveTelemetry,
            backlog: &Backlog,
            prepared: Option<&mut StopInput>,
            run: &StopRun,
            sampled: u64,
        ) -> bool {
            // This loan ends before the wake or BLE handoff.
            self.edit().commit_live(
                input, live, at, pressure, scale, stopped, drive, backlog, prepared, run, sampled,
            )
        }
    }
}

#[cfg(any(
    target_arch = "xtensa",
    all(feature = "machine-events-host", feature = "pump-host")
))]
mod telemetry {
    use super::Access;
    use crate::snapshots::{Inlet, MachineSnapshot, Signals, ThermalReading};

    impl Access {
        #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
        pub(crate) fn idle(&mut self, input: &Signals, now: u64) -> bool {
            let machine = self.edit();
            machine
                .pump
                .observe_idle(input, machine.status.shot_live.phase, now)
        }

        #[cfg(any(
            target_arch = "xtensa",
            all(feature = "machine-events-host", feature = "pump-host")
        ))]
        pub(crate) fn run(&self) -> crate::snapshots::StopRun {
            self.view().readings.run()
        }

        pub(crate) fn targets(&self) -> (f32, f32) {
            // SAFETY: target changes use the same critical section.
            let (brew, steam, _) = unsafe { crate::job_adapter::targets_locked() };
            (brew, steam)
        }

        pub(crate) fn thermal(&self, flow: &mut Inlet, input: &mut ThermalReading) {
            let machine = self.view();
            *flow = super::super::projection::inlet_view(&machine.pump.drive);
            machine.thermal(input);
        }

        pub(crate) fn publish_snapshot(
            &mut self,
            snapshot: &mut MachineSnapshot,
            input: &Signals,
            powered: u64,
        ) -> bool {
            let machine = self.edit();
            let reset = machine.commit_machine(snapshot, input, powered);
            // SAFETY: publish the event cursor before releasing the same lock.
            unsafe { machine.readings.publish_cursor() };
            reset
        }
    }
}
