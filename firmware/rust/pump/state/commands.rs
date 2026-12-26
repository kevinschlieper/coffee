//! Workspace and brew commands. Admission and publication share the
//! decision lock. Notifications and UART work run after dropping it.
#![forbid(unsafe_code)]
use super::access::notify_pump as notify;
use super::{Access, Id, Learning, Settings, decision, next, owner, shot};
use crate::{
    pump::{Model, learn::Fit},
    recorder::constants::LIVE_IDLE,
    snapshots::{DriveStop, Recipe},
};
use core::mem::MaybeUninit;

pub(super) fn recipe(live: bool, out: &mut MaybeUninit<Recipe>) -> bool {
    let mut access = Access::enter();
    let (_, recipes, shot, _) = access.parts();
    if live {
        let Some(recipe) = recipes.active_recipe().filter(|_| shot.phase != LIVE_IDLE) else {
            return false;
        };
        out.write(*recipe);
        true
    } else {
        out.write(*recipes.selected()).id[0] != 0
    }
}

pub(super) fn select_interface(mode: u8, idle_generation: u32) -> bool {
    {
        let mut access = Access::enter();
        let (pump, _, shot, _) = access.parts();
        if shot.phase != LIVE_IDLE
            || pump.worker_created == 0
            || pump.stop.pending != 0
            || !pump.drive.request(mode, idle_generation)
        {
            return false;
        }
        pump.drive.readiness = super::WAITING;
        pump.drive
            .calibration(0, &super::receipts::Readback::default(), &[]);
        pump.drive.error[0] = 0;
        access.pending_interface();
    }
    notify();
    true
}

pub(crate) fn admit(
    id: &Id,
    owner_id: u32,
    run_generation: u32,
    lifecycle_epoch: u32,
    admitted_us: u64,
) -> bool {
    let stop = DriveStop {
        pending: 0,
        owner_id,
        run_generation,
        lifecycle_epoch,
        admitted_us,
    };
    let now = super::commands_adapter::clock();
    let mut access = Access::enter();
    let (pump, _, live, observations) = access.parts();
    pump.admit(id, &stop, live, &observations.drive_run(), now)
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) fn cancel(id: &Id, owner: u32, generation: u32, epoch: u32) -> bool {
    Access::enter()
        .parts()
        .0
        .cancel(id, owner, generation, epoch)
}

pub(crate) fn failed(shot_id: Id, revision: u32) {
    let mut access = Access::enter();
    let pump = access.parts().0;
    let drive = &mut pump.drive;
    if drive.shot_active != 0
        && decision::same(&drive.shot_id, &shot_id)
        && revision != 0
        && drive.preinfusion.generation == revision
    {
        drive.preinfusion.stop_request_failed();
        next(&mut pump.generation);
    }
}

pub(super) enum Manual {
    Override(u32),
    Reset(u64),
}

pub(super) fn manual(shot_id: Id, generation: u32, operation: Manual) -> bool {
    let (wake, idle) = {
        let mut access = Access::enter();
        let pump = access.parts().0;
        if pump.stop.pending != 0 {
            return false;
        }
        let drive = &mut pump.drive;
        let before = drive.desired_generation;
        let accepted = match operation {
            Manual::Override(percent) => drive.manual(&shot_id, generation, percent),
            Manual::Reset(at) => drive.reset(&shot_id, generation, at),
        };
        if !accepted {
            return false;
        }
        next(&mut pump.generation);
        (
            before != drive.desired_generation,
            drive.shot_active == 0 && drive.idle_apply_pending != 0,
        )
    };
    if wake {
        notify();
    }
    if idle {
        crate::control::brew::cancel_prime();
    }
    true
}

#[repr(u32)]
pub(super) enum FlowWrite {
    Applied = 0,
    InvalidSettings,
    InvalidLearning,
    Stale,
    Exhausted,
    Rejected,
}

pub(super) fn configure(
    settings: &Settings,
    model: Option<&Model>,
    learning: Option<&Learning>,
    expected: u32,
) -> FlowWrite {
    let candidate = match shot::Calibration::prepare(settings, model, learning) {
        Ok(candidate) => candidate,
        Err(reason) => return reason,
    };
    let result = shot::configure(Access::enter().parts().0, expected, candidate);
    match result {
        Err(reason) => reason,
        Ok(wake) => {
            if wake {
                notify();
            }
            FlowWrite::Applied
        }
    }
}

pub(super) fn fit(id: &Id, revision: u32, out: &mut MaybeUninit<Fit>) -> bool {
    owner::fit(Access::enter().parts().0, id, revision, out)
}

pub(super) fn learn(id: &Id, revision: u32, value: &Learning) -> FlowWrite {
    let Some(learning) = shot::Evidence::new(value) else {
        return FlowWrite::InvalidLearning;
    };
    if owner::learn(Access::enter().parts().0, id, revision, learning) {
        FlowWrite::Applied
    } else {
        FlowWrite::Rejected
    }
}

pub(crate) fn steam_ready() -> bool {
    let mut access = Access::enter();
    let (pump, _, _, observations) = access.parts();
    if !pump.drive.steam_ready() {
        return false;
    }
    let mut input = observations.signals();
    input.now_us = super::commands_adapter::clock();
    input.steam_safe()
}

// Drop the previous client's request, preserving the live recording and
// the pinned recipe until the physical shot ends.
#[inline(never)]
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) fn release() {
    let wake = {
        let mut access = Access::enter();
        let (pump, recipes, _, _) = access.parts();
        recipes.finish_request();
        pump.stop = DriveStop::EMPTY;
        let drive = &mut pump.drive;
        let before = drive.desired_generation;
        drive.flush(false);
        if drive.shot_active != 0 {
            let shot = drive.shot_id;
            drive.end(&shot, super::DEFAULT.into());
        } else if drive.idle_request_valid != 0 {
            drive.reset_idle();
        }
        // Detach revokes authority even when the client had no target.
        next(&mut pump.generation);
        before != drive.desired_generation
    };
    if wake {
        notify();
    }
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) fn flush(active: bool) -> bool {
    let wake = {
        let mut access = Access::enter();
        let pump = access.parts().0;
        let changed = pump.drive.flush(active);
        if changed {
            next(&mut pump.generation);
        }
        changed
    };
    if wake {
        notify();
    }
    !active || wake
}
