//! Workspace and brew commands. Admission and publication share the
//! decision lock. Notifications and UART work run after dropping it.
#![forbid(unsafe_code)]
use super::access::coffee_data_plane_pump_strength_startup_notify as notify;
use super::{Access, Id, Learning, Request, Settings, op, owner, shot};
use crate::{
    pump::{Model, learn::Fit},
    recorder::constants::LIVE_IDLE,
    snapshots::{DriveEffects, DriveStop, Recipe},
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
    let request = Request {
        start_percent: mode,
        revision: idle_generation,
        ..Request::EMPTY
    };
    {
        let mut access = Access::enter();
        let (pump, _, shot, _) = access.parts();
        if shot.phase != LIVE_IDLE
            || pump.worker_created == 0
            || !owner::command(pump, op::QUEUE_INTERFACE, &request, None)
        {
            return false;
        }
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

pub(super) fn failed(shot_id: Id, revision: u32) {
    let request = Request {
        shot_id,
        revision,
        ..Request::EMPTY
    };
    owner::command(Access::enter().parts().0, op::STOP_FAILED, &request, None);
}

pub(super) fn manual(shot_id: Id, revision: u32, percent: Option<u32>) -> bool {
    let (command, at, percent) = match percent {
        Some(p @ 0..=100) => (op::OVERRIDE, 0, p),
        Some(_) => return false,
        None => (op::RESET, super::commands_adapter::clock(), 0),
    };
    let request = Request {
        shot_id,
        revision,
        percent,
        at,
        ..Request::EMPTY
    };
    let mut effects = DriveEffects::EMPTY;
    let accepted = owner::command(
        Access::enter().parts().0,
        command,
        &request,
        Some(&mut effects),
    );
    if effects.notify != 0 {
        notify();
    }
    if effects.idle_started != 0 {
        crate::control::brew::cancel_prime();
    }
    accepted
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

pub(super) fn steam_ready() -> bool {
    let mut access = Access::enter();
    let (pump, _, _, observations) = access.parts();
    if !pump.drive.steam_ready() {
        return false;
    }
    let mut input = observations.signals();
    input.now_us = super::commands_adapter::clock();
    crate::brew::input::coffee_brew_steam_input_safe(Some(&input))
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
        owner::command(pump, op::RELEASE, &Request::EMPTY, None)
    };
    if wake {
        notify();
    }
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) fn flush(active: bool) -> bool {
    let request = Request {
        active: active.into(),
        ..Request::EMPTY
    };
    let wake = owner::command(Access::enter().parts().0, op::FLUSH, &request, None);
    if wake {
        notify();
    }
    !active || wake
}
