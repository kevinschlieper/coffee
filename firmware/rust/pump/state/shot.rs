#![forbid(unsafe_code)]
use super::*;

use crate::snapshots::PumpRecipe;
include!(concat!(env!("OUT_DIR"), "/acquisition.rs"));

const MAX_REVISION: u32 = 0x7fff_fffe;

impl State {
    fn restore_calibration(&mut self) {
        self.frequency_valid = self.calibrated() as u8;
        self.frequency_hz = if self.frequency_valid != 0 {
            self.startup_calibration_frequency_hz
        } else {
            0
        };
        self.calibration_ready = self.frequency_valid;
    }

    pub(super) fn begin(&mut self, id: &Id, recipe: &PumpRecipe, at: u64) -> bool {
        let mut shot = [0; 33];
        if self.brew_flush_override != 0
            || recipe.recipe_revision == 0
            || recipe.pump_strength_percent > 100
            || !decision::copy_id(&mut shot, id)
            || recipe.recipe_id[0] == 0
            || recipe.recipe_id.iter().all(|&byte| byte != 0)
        {
            return false;
        }
        let pre = recipe.preinfusion_enabled != 0;
        let mut preinfusion = if pre {
            let mut slot = MaybeUninit::uninit();
            let Some(controller) = Preinfusion::begin(
                &mut slot,
                true,
                recipe.preinfusion_start_percent,
                recipe.preinfusion_target_pressure_mbar,
                recipe.bloom_duration_s,
                at,
                recipe.pressurized_bloom_duration_s,
                ACQUIRE_SECONDS as f32,
            ) else {
                return false;
            };
            *controller
        } else {
            Preinfusion::default()
        };
        let idle =
            self.idle_request_valid != 0 && self.desired_valid != 0 && self.desired_percent <= 100;
        let target = self.desired_percent;
        let manual = idle && self.flow_enabled == 0 && !pre;
        let base = if idle && self.flow_enabled != 0 && !pre {
            target
        } else {
            recipe.pump_strength_percent
        };
        self.shot_active = 1;
        self.flow_shot_revision = self.flow_revision;
        self.shot_id = shot;
        self.shot_recipe_percent = recipe.pump_strength_percent;
        self.restore_calibration();
        self.active_override = manual as u8;
        self.active_override_percent = if manual { target } else { 0 };
        self.clear_pending();
        self.idle_request_valid = 0;
        self.idle_apply_pending = 0;
        self.flow.begin(
            &self.flow_settings,
            recipe.target_output_g,
            recipe.target_time_s,
            base,
        );
        if manual {
            self.flow.manual(target);
        }
        self.reset_once = 0;
        self.set_target(if pre {
            recipe.preinfusion_start_percent
        } else if idle {
            target
        } else {
            self.shot_recipe_percent
        });
        if pre {
            preinfusion.generation = self.desired_generation;
        }
        self.preinfusion = preinfusion;
        next(&mut self.idle_generation);
        true
    }

    pub(super) fn bloom(
        &mut self,
        at: u64,
        valid: bool,
        fresh: bool,
        pressure: i32,
        bloom: f32,
        pressurized: f32,
    ) -> bool {
        if self.shot_active == 0
            || self.preinfusion.enabled == 0
            || !self
                .preinfusion
                .observe(true, at, valid, fresh, pressure, bloom, pressurized)
        {
            return false;
        }
        let target = match self.preinfusion.phase {
            pre::BLOOM | pre::FAILED => 0,
            pre::BREW if self.active_override == 0 => {
                if self.flow.limited == 0 {
                    self.flow.output = self.shot_recipe_percent as f32;
                }
                self.shot_recipe_percent
            }
            _ => self.desired_percent,
        };
        if target != self.desired_percent {
            self.set_target(target);
        }
        true
    }

    pub(super) fn bloom_drive(&mut self, percent: u32) -> bool {
        if self.shot_active == 0
            || self.preinfusion.enabled == 0
            || self.preinfusion.phase != pre::PRESSURIZED
            || percent > 100
        {
            return false;
        }
        if self.desired_percent != percent as u8 {
            self.set_target(percent as u8);
        }
        true
    }

    pub(super) fn end(&mut self, id: &Id, percent: u32) -> bool {
        if self.shot_active == 0 || self.shot_id != *id || percent > 100 {
            return false;
        }
        self.shot_active = 0;
        self.active_override = 0;
        self.active_override_percent = 0;
        self.idle_request_valid = 0;
        self.idle_apply_pending = 1;
        self.shot_id[0] = 0;
        self.preinfusion = Preinfusion::default();
        self.restore_calibration();
        self.flow.initialize();
        self.flow.status(if self.flow_enabled != 0 {
            flow::WAIT_SHOT
        } else {
            flow::DISABLED
        });
        self.reset_once = 0;
        self.set_target(if self.steam_mode != 0 {
            DEFAULT
        } else {
            percent as u8
        });
        next(&mut self.idle_generation);
        true
    }

    pub(super) fn configure(&mut self, v: &Settings, expected: u32) -> bool {
        if !v.valid() || self.flow_revision != expected || expected >= MAX_REVISION {
            return false;
        }
        self.install(v);
        true
    }

    fn install(&mut self, v: &Settings) {
        self.flow_settings = *v;
        self.flow_enabled = v.enabled;
        self.flow_delay_ms = v.delay;
        self.flow_revision += 1;
        if self.shot_active == 0 {
            self.flow.status(if v.enabled != 0 {
                flow::WAIT_SHOT
            } else {
                flow::DISABLED
            });
        } else if v.enabled == 0 {
            let automated = self.flow.enabled != 0;
            self.flow.disable();
            if automated
                && self.active_override == 0
                && self.desired_percent != self.shot_recipe_percent
            {
                self.set_target(self.shot_recipe_percent);
            }
        } else if self.flow.enabled == 0 {
            self.flow.status(flow::NEXT_SHOT);
        }
    }

    pub(super) fn promote(&mut self, id: &Id, expected: u32, shot: u32, v: &Learning) -> bool {
        Evidence::new(v).is_some_and(|learning| self.promote_checked(id, expected, shot, learning))
    }

    pub(super) fn promote_checked(
        &mut self,
        id: &Id,
        expected: u32,
        shot: u32,
        learning: Evidence<'_>,
    ) -> bool {
        let v = learning.0;
        if !valid(id)
            || self.flow_revision != expected
            || self.flow_shot_revision != shot
            || (self.shot_active != 0 && self.shot_id == *id)
        {
            return false;
        }
        self.flow_settings.exponent = v.exponent;
        self.flow_settings.coefficient = v.coefficient;
        self.flow_settings.delay = v.delay;
        self.flow_delay_ms = v.delay;
        true
    }
}

// These immutable inputs belong to the caller until publication ends.
// Checking the covariance and delay evidence does not require the lock.
#[derive(Clone, Copy)]
pub(super) struct Evidence<'a>(&'a Learning);

impl<'a> Evidence<'a> {
    pub(super) fn new(input: &'a Learning) -> Option<Self> {
        input.valid().then_some(Self(input))
    }

    #[cfg(any(target_arch = "xtensa", feature = "pump-api-host"))]
    pub(super) fn prior(self) -> &'a Learning {
        self.0
    }
}

#[cfg(any(target_arch = "xtensa", feature = "pump-api-host"))]
pub(super) struct Calibration<'a> {
    settings: &'a Settings,
    model: Option<&'a crate::pump::Model>,
    learning: Option<Evidence<'a>>,
}

#[cfg(any(target_arch = "xtensa", feature = "pump-api-host"))]
impl<'a> Calibration<'a> {
    // Invalid settings and learning records are argument errors. A
    // mismatched prior or curve is a rejected update. The caller still
    // checks the live revision before returning that outcome.
    pub(super) fn prepare(
        settings: &'a Settings,
        model: Option<&'a crate::pump::Model>,
        learning: Option<&'a Learning>,
    ) -> Result<Option<Self>, commands::FlowWrite> {
        let learning = match learning {
            Some(input) => Some(Evidence::new(input).ok_or(commands::FlowWrite::InvalidLearning)?),
            None => None,
        };
        if !settings.valid() {
            return Err(commands::FlowWrite::InvalidSettings);
        }
        if let Some(Evidence(prior)) = learning {
            if (prior.exponent - settings.exponent).abs() > 0.0001
                || (prior.coefficient - settings.coefficient).abs() > 0.0001
                || prior.delay != settings.delay
            {
                return Ok(None);
            }
        }
        if let Some(m) = model {
            if m.flow_valid > 1
                || m.pressure_valid > 1
                || m.flow.iter().any(|v| *v > 2000)
                || m.pressure.iter().any(|v| *v > 12000)
            {
                return Ok(None);
            }
        }
        Ok(Some(Self {
            settings,
            model,
            learning,
        }))
    }

    // Only the owner calls this after accepting the live revision.
    // Return whether the worker needs a new drive target.
    fn publish(self, owner: &mut Owner) -> bool {
        let state = &mut owner.drive;
        let old = state.flow_settings;
        let generation = state.desired_generation;
        state.install(self.settings);
        if let Some(model) = self.model {
            owner.model = *model;
        }
        if let Some(learning) = self.learning {
            owner.prior = *learning.prior();
        } else {
            owner.prior.revise(&old, self.settings);
        }
        owner.model_revision = state.flow_revision;
        generation != state.desired_generation
    }
}

#[cfg(any(target_arch = "xtensa", feature = "pump-api-host"))]
pub(super) fn configure(
    owner: &mut Owner,
    expected: u32,
    calibration: Option<shot::Calibration<'_>>,
) -> Result<bool, commands::FlowWrite> {
    // Return the reason from the same observation that decides the
    // write. A subsequent status query could see a different revision.
    use commands::FlowWrite;
    if owner.drive.flow_revision != expected {
        return Err(FlowWrite::Stale);
    }
    if expected >= MAX_REVISION {
        return Err(FlowWrite::Exhausted);
    }
    if owner.stop.pending != 0 {
        return Err(FlowWrite::Rejected);
    }
    let wake = calibration.ok_or(FlowWrite::Rejected)?.publish(owner);
    next(&mut owner.generation);
    Ok(wake)
}
