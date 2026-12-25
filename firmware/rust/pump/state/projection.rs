//! Detached pump projections. Callers name only the outputs they need.
#![forbid(unsafe_code)]
use super::*;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
use crate::snapshots::Snapshot;
use crate::snapshots::{Inlet, PumpStatus};

pub(super) fn drive(s: &State, d: &mut PumpStatus) {
    d.idle_generation = s.idle_generation;
    d.desired_generation = s.desired_generation;
    d.selected_recipe_revision = s.selected_recipe_revision;
    d.pending_recipe_revision = s.pending_recipe_revision;
    d.worker_available = s.worker_available;
    d.shot_active = s.shot_active;
    d.selected_percent = s.selected_percent;
    d.shot_recipe_percent = s.shot_recipe_percent;
    d.pending_override = s.pending_override;
    d.pending_percent = s.pending_percent;
    d.idle_request_valid = s.idle_request_valid;
    d.idle_apply_pending = s.idle_apply_pending;
    d.active_override = s.active_override;
    d.active_override_percent = s.active_override_percent;
    d.set_ack_uncertain = s.set_ack_uncertain;
    d.recovery_pending = s.recovery_pending;
    d.desired_valid = s.desired_valid;
    d.desired_percent = s.desired_percent;
    d.acknowledged_valid = s.acknowledged_valid;
    d.acknowledged_percent = s.acknowledged_percent;
    d.readiness = s.readiness;
    d.frequency_valid = s.frequency_valid;
    d.frequency_hz = s.frequency_hz;
    d.calibration_ready = s.calibration_ready;
    d.reset_once = s.reset_once;
    d.flow_enabled = s.flow_enabled;
    d.flow_shot_enabled = s.flow.enabled;
    d.flow_target_valid = s.flow.target_valid;
    d.flow_observed_valid = s.flow.observed_valid;
    d.flow_prediction_valid =
        (s.flow.state == flow::TRACKING.0 && s.flow.predicted.is_finite()) as u8;
    d.flow_at_limit = s.flow.at_limit;
    d.flow_pressure_inhibited = s.flow.limited;
    d.flow_pressure_limited = s.flow.limited;
    d.flow_ramp_complete = s.flow.ramp;
    d.flow_effective_pressure_limit_mbar = s.flow.limit;
    d.flow_estimated_opv_mbar = s.flow.opv;
    d.flow_change_pending = (s.shot_active != 0 && s.flow_settings != s.flow.settings) as u8;
    d.flow_state = s.flow.state;
    d.flow_reason = s.flow.reason;
    d.flow_delay_ms = s.flow_delay_ms;
    d.flow_shot_delay_ms = s.flow.delay;
    d.flow_revision = s.flow_revision;
    d.flow_shot_revision = s.flow_shot_revision;
    d.flow_sample_received_us = s.flow.sampled;
    d.flow_ramp_complete_us = s.flow.handoff;
    d.flow_target_output_g = s.flow.grams;
    d.flow_target_time_s = s.flow.seconds;
    d.flow_target_g_s = s.flow.target;
    d.flow_observed_g_s = s.flow.observed;
    d.flow_predicted_g_s = s.flow.predicted;
    d.flow_target_drive_percent = s.flow.drive;
    d.flow_effective_percent = s.desired_percent as f32;
    d.flow_settings = s.flow_settings;
    d.flow_shot_settings = if s.shot_active != 0 {
        s.flow.settings
    } else {
        s.flow_settings
    };
    d.preinfusion_enabled = s.preinfusion.enabled;
    d.preinfusion_phase = s.preinfusion.phase;
    d.preinfusion_failure_reason = s.preinfusion.reason;
    d.preinfusion_stop_request_failed = s.preinfusion.stop_failed;
    d.preinfusion_start_percent = s.preinfusion.percent;
    d.preinfusion_target_pressure_mbar = s.preinfusion.pressure;
    d.preinfusion_acquisition_deadline_us = s.preinfusion.deadline;
    d.bloom_start_us = s.preinfusion.bloom_start;
    d.bloom_end_us = s.preinfusion.bloom_end;
    d.normal_brew_start_us = s.preinfusion.brew_start;
    d.startup_calibration_state = s.startup_calibration_state;
    d.startup_calibration_valid = s.startup_calibration_valid;
    d.startup_calibration_frequency_valid = s.startup_calibration_frequency_valid;
    d.startup_calibration_frequency_hz = s.startup_calibration_frequency_hz;
    d.startup_calibration_get_valid = s.startup_calibration_get_valid;
    d.startup_calibration_get_percent = s.startup_calibration_get_percent;
    port::copy(
        &mut d.startup_calibration_error,
        &s.startup_calibration_error,
    );
    d.selected_recipe_id = s.selected_recipe_id;
    d.pending_recipe_id = s.pending_recipe_id;
    d.shot_id = s.shot_id;
    port::copy(&mut d.error, &s.error);
}

pub(super) fn status(owner: &Owner, out: &mut PumpStatus) {
    drive(&owner.drive, out);
    out.flow_model_flow_valid = owner.model.flow_valid;
    out.flow_model_pressure_valid = owner.model.pressure_valid;
    out.flow_model_revision = owner.model_revision;
    out.flow_learning_state = owner.prior;
    out.flow_learning_completed_shot_id = owner.completed;
    out.flow_learning_completed_revision = owner.revision;
}

impl State {
    pub(super) fn steam_ready(&self) -> bool {
        self.steam_mode != 0
            && self.worker_available != 0
            && self.shot_active == 0
            && self.active_override == 0
            && self.brew_flush_override == 0
            && self.desired_valid != 0
            && self.desired_percent == DEFAULT
            && self.set_ack_uncertain == 0
    }
}

pub(super) fn inlet_view(s: &State) -> Inlet {
    Inlet {
        last_sample_us: s.flow.sampled,
        predicted_flow_g_s: s.flow.predicted,
        state: s.flow.state,
    }
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(super) fn brew(s: &State, snapshot: &mut Snapshot) {
    if snapshot.pump_recipe.valid == 0 || snapshot.pump_recipe.profile_kind != 1 {
        s.project(&mut snapshot.pump_decision);
    }
    let request = &mut snapshot.native_request;
    if request.valid != 0 {
        request.flow_ramp_complete = s.flow.ramp;
        request.flow_ramp_complete_us = s.flow.handoff;
        let live = &snapshot.shot_live;
        request.output_so_far_g = if request.execution_start_us == live.start_monotonic_us
            && decision::same(&request.shot_id, &live.shot_id)
            && live.has_last_weight_delta != 0
            && live.last_weight_delta_cg > 0
        {
            live.last_weight_delta_cg as f32 / 100.0
        } else {
            0.0
        };
    }
    if s.shot_active != 0 && s.preinfusion.phase == pre::FAILED {
        snapshot.preinfusion_failure_reason = s.preinfusion.reason;
        snapshot.preinfusion_generation = s.preinfusion.generation;
        snapshot.preinfusion_shot_id = s.shot_id;
    }
}
