//! The live pump, calibration, delayed fit and command generation are
//! one publication. Only the Rust machine owner supplies storage.
#![forbid(unsafe_code)]
use super::*;
#[cfg(any(
    target_arch = "xtensa",
    all(feature = "machine-events-host", feature = "pump-host"),
    feature = "pump-api-host"
))]
use crate::snapshots::DriveEffects;
use crate::{
    pump::{Model, learn::Fit},
    snapshots::DriveStop,
};

#[repr(C)]
pub(crate) struct Owner {
    pub(super) drive: State,
    pub(super) model: Model,
    pub(super) prior: Learning,
    pub(super) fit: Fit,
    pub(super) completed: Id,
    pub(super) initialized: u8,
    pub(super) telemetry_ready: u8,
    pub(super) worker_created: u8,
    pub(super) revision: u32,
    pub(super) model_revision: u32,
    pub(super) generation: u32,
    pub(super) stop: DriveStop,
}

const _: () = assert!(size_of::<Owner>() == 1288 && align_of::<Owner>() <= 8);

impl Owner {
    #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
    pub(crate) fn bind(&mut self, recipes: &mut crate::brew::recipes::Recipes) {
        self.telemetry_ready = 0;
        let recipe = recipes.initial();
        self.drive.select_recipe(
            &recipe.id,
            recipe.revision,
            recipe.pump_strength_percent.into(),
        );
    }

    pub(crate) fn detach(&mut self) -> bool {
        if self.initialized == 0 {
            return false;
        }
        let drive = &mut self.drive;
        let generation = drive.desired_generation;
        let mut defaults = *Settings::defaults(&mut MaybeUninit::uninit());
        defaults.enabled = 0;
        if drive.flow_settings != defaults {
            drive.configure(&defaults, drive.flow_revision);
        }
        self.model = Model::default();
        self.model_revision = 0;
        self.completed[0] = 0;
        self.revision = u32::MAX;
        self.prior = Learning::default();
        self.prior.configure(&defaults);
        next(&mut self.generation);
        generation != drive.desired_generation
    }
}

#[cfg(any(
    target_arch = "xtensa",
    all(feature = "machine-events-host", feature = "pump-host"),
    feature = "pump-api-host"
))]
pub(super) fn command(
    owner: &mut Owner,
    command: u8,
    request: &Request,
    effects: Option<&mut DriveEffects>,
) -> bool {
    if owner.stop.pending != 0 && matches!(command, op::OVERRIDE | op::RESET | op::QUEUE_INTERFACE)
    {
        if let Some(effects) = effects {
            *effects = DriveEffects::EMPTY;
        }
        return false;
    }
    if command == op::RELEASE {
        owner.stop = DriveStop::EMPTY;
    }
    let accepted = coffee_pump_apply(&mut owner.drive, command, request, None, None, effects);
    // A detach revokes the old client's authority even if it had no target.
    if command == op::RELEASE
        || (accepted
            && matches!(
                command,
                op::OVERRIDE | op::RESET | op::STOP_FAILED | op::FLUSH
            ))
    {
        next(&mut owner.generation);
    }
    accepted
}

#[cfg(any(target_arch = "xtensa", feature = "pump-api-host"))]
pub(super) fn fit(owner: &Owner, id: &Id, revision: u32, out: &mut MaybeUninit<Fit>) -> bool {
    if revision != owner.revision || !decision::same(&owner.completed, id) {
        return false;
    }
    out.write(owner.fit);
    true
}

#[cfg(any(target_arch = "xtensa", feature = "pump-api-host"))]
pub(super) fn learn(
    owner: &mut Owner,
    id: &Id,
    revision: u32,
    learning: shot::Evidence<'_>,
) -> bool {
    if owner.drive.shot_active != 0
        || revision != owner.revision
        || !decision::same(&owner.completed, id)
        || !owner
            .drive
            .promote_checked(id, revision, revision, learning)
    {
        return false;
    }
    owner.prior = *learning.prior();
    next(&mut owner.generation);
    true
}

impl Owner {
    #[cfg(any(
        target_arch = "xtensa",
        all(feature = "machine-events-host", feature = "pump-host")
    ))]
    pub(crate) fn steam(&mut self, active: u8) -> bool {
        command(
            self,
            op::STEAM,
            &Request {
                active,
                ..Request::EMPTY
            },
            None,
        )
    }

    #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
    pub(crate) fn project(&self, out: &mut crate::snapshots::Snapshot) {
        projection::brew(&self.drive, out)
    }
}
