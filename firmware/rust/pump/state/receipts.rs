//! Publish pump readings under the machine lock. No driver call or
//! reference to the worker's scratch survives the handoff.
#![forbid(unsafe_code)]
use super::*;
use crate::snapshots::PumpReceipt;
use link::copy;

pub(in crate::pump) enum Change {
    Cancelled,
    Select(u8),
}

#[derive(Default)]
pub(in crate::pump) struct Readback {
    pub frequency: Option<u8>,
    pub level: Option<u8>,
}

pub(in crate::pump) struct Target {
    pub receipt: PumpReceipt,
    pub shot_id: Id,
    pub active: bool,
    pub uncertain: bool,
    pub calibrated: bool,
}

impl Target {
    pub(in crate::pump) const EMPTY: Self = Self {
        receipt: PumpReceipt::EMPTY,
        shot_id: [0; 33],
        active: false,
        uncertain: false,
        calibrated: false,
    };
}

impl State {
    pub(super) fn request(&mut self, mode: u8, idle: u32) -> bool {
        if !matches!(mode, link::UART | link::I2C)
            || idle == 0
            || self.shot_active != 0
            || self.steam_mode != 0
            || self.idle_generation != idle
            || self.interface_request_pending != 0
            || self.interface_request_active != 0
            || self.idle_request_valid != 0
            || self.idle_apply_pending != 0
            || self.active_override != 0
            || self.brew_flush_override != 0
            || self.set_ack_uncertain != 0
            || self.recovery_pending != 0
            || self.reset_once != 0
            || matches!(self.startup_calibration_state, 2..=VERIFYING)
        {
            return false;
        }
        self.interface_request_pending = 1;
        self.interface_request_mode = mode;
        self.interface_request_cancelled = 0;
        self.interface_switch_issued = 0;
        self.interface_request_idle_generation = idle;
        true
    }

    pub(super) fn take(&mut self) -> Option<Change> {
        if self.interface_request_pending == 0 {
            return None;
        }
        self.interface_request_pending = 0;
        if self.shot_active != 0 || self.idle_generation != self.interface_request_idle_generation {
            self.interface_request_idle_generation = 0;
            return Some(Change::Cancelled);
        }
        self.interface_request_active = 1;
        self.interface_request_cancelled = 0;
        self.interface_switch_issued = 0;
        Some(Change::Select(self.interface_request_mode))
    }

    pub(super) fn preempt(&mut self) {
        if self.interface_request_active != 0 && self.interface_switch_issued == 0 {
            self.interface_request_cancelled = 1;
        }
    }

    #[cfg(any(
        target_arch = "xtensa",
        feature = "dimmer-host",
        feature = "machine-host"
    ))]
    fn available(&self) -> bool {
        self.interface_request_active != 0
            && self.interface_request_cancelled == 0
            && self.shot_active == 0
    }

    pub(super) fn finish(&mut self, failure: Option<&[u8]>) {
        self.interface_request_active = 0;
        self.interface_request_cancelled = 0;
        self.interface_switch_issued = 0;
        self.interface_request_idle_generation = 0;
        self.frequency_valid = 0;
        self.frequency_hz = 0;
        self.calibration_ready = 0;
        self.startup_calibration_state = if failure.is_some() { RETRY } else { 0 };
        self.startup_calibration_valid = 0;
        self.startup_calibration_frequency_valid = 0;
        self.startup_calibration_frequency_hz = 0;
        self.startup_calibration_get_valid = 0;
        self.startup_calibration_get_percent = 0;
        copy(&mut self.error, failure.unwrap_or_default());
        self.waiting();
    }

    pub(super) fn calibration(&mut self, state: u8, sample: &Readback, error: &[u8]) {
        let confirmed = state == CALIBRATED
            && matches!(sample.frequency, Some(45..=65))
            && sample.level == Some(0);
        self.startup_calibration_state = if !confirmed && state == CALIBRATED {
            VERIFYING
        } else {
            state
        };
        self.startup_calibration_valid = confirmed as u8;
        self.startup_calibration_frequency_valid = sample.frequency.is_some() as u8;
        self.startup_calibration_frequency_hz = sample.frequency.unwrap_or(0);
        self.startup_calibration_get_valid = sample.level.is_some() as u8;
        self.startup_calibration_get_percent = sample.level.unwrap_or(0);
        self.frequency_valid = confirmed as u8;
        self.frequency_hz = if confirmed {
            self.startup_calibration_frequency_hz
        } else {
            0
        };
        self.calibration_ready = confirmed as u8;
        copy(&mut self.startup_calibration_error, error);
        if confirmed && self.shot_active == 0 && self.idle_request_valid == 0 {
            self.desired_percent = DEFAULT;
            self.desired_valid = 1;
            self.idle_apply_pending = 1;
            self.reset_once = 0;
            self.waiting();
            next(&mut self.desired_generation);
        }
    }

    pub(super) fn target(&self, t: &mut Target) -> bool {
        t.active = false;
        t.uncertain = self.set_ack_uncertain != 0;
        t.calibrated = self.startup_calibration_valid != 0;
        t.receipt.desired_generation = self.desired_generation;
        if self.worker_available == 0 || self.desired_valid == 0 {
            return false;
        }
        if self.set_ack_uncertain != 0 {
            if self.recovery_pending == 0 {
                return false;
            }
        } else if self.reset_once == 0
            && self.idle_apply_pending == 0
            && ((self.shot_active == 0 && self.brew_flush_override == 0)
                || (self.acknowledged_valid != 0
                    && self.acknowledged_percent == self.desired_percent))
        {
            return false;
        }
        t.receipt.percent = self.desired_percent;
        t.shot_id = self.shot_id;
        t.active = self.shot_active != 0;
        true
    }

    pub(super) fn acknowledge(&mut self, percent: u8) -> bool {
        if percent > 100 {
            return false;
        }
        self.acknowledged_valid = 1;
        self.acknowledged_percent = percent;
        self.set_ack_uncertain = 0;
        self.recovery_pending = 0;
        self.error[0] = 0;
        if self.desired_percent == percent {
            self.readiness = READY;
            self.reset_once = 0;
            self.idle_apply_pending = 0;
        } else {
            // An older write succeeded while the next target was already published.
            self.waiting();
        }
        true
    }

    pub(super) fn set_failed(&mut self) {
        self.set_ack_uncertain = 1;
        self.recovery_pending = 1;
        self.readiness = ERROR;
        copy(&mut self.error, link::SET_NO_ACK);
    }
}

#[cfg(any(
    target_arch = "xtensa",
    feature = "dimmer-host",
    feature = "machine-host"
))]
impl Access {
    // Limit the lock and the drive loan to one synchronous operation.
    fn apply<R>(action: impl FnOnce(&mut State, bool) -> R) -> R {
        let mut access = Self::enter();
        let (pump, _, live, _) = access.parts();
        action(
            &mut pump.drive,
            live.phase == crate::recorder::constants::LIVE_IDLE,
        )
    }

    pub(in crate::pump) fn target(out: &mut Target) -> bool {
        Self::apply(|s, _| {
            if s.set_ack_uncertain != 0 {
                s.recovery_pending = 1;
            }
            s.target(out)
        })
    }

    pub(in crate::pump) fn take_switch() -> Option<Change> {
        Self::apply(|s, _| s.take())
    }

    // Issuing the switch and preemption by a new shot use the same
    // publication guard. After issue, cancellation is too late.
    pub(in crate::pump) fn switch_current(issue: bool) -> bool {
        Self::apply(|s, idle| {
            let ok = idle
                && s.available()
                && s.interface_switch_issued == 0
                && s.idle_generation == s.interface_request_idle_generation;
            if ok && issue {
                s.interface_switch_issued = 1;
            }
            ok
        })
    }

    pub(in crate::pump) fn switch_committed() -> bool {
        Self::apply(|s, idle| idle && s.available() && s.interface_switch_issued != 0)
    }

    pub(in crate::pump) fn finish_switch(failure: Option<&[u8]>) {
        Self::apply(|s, _| s.finish(failure));
    }

    pub(in crate::pump) fn cancel_switch(error: &[u8]) {
        Self::apply(|s, _| copy(&mut s.error, error));
    }

    pub(in crate::pump) fn worker_available(ready: bool, error: &[u8]) {
        Self::apply(|s, _| s.worker(ready, error));
    }

    pub(in crate::pump) fn acknowledge(percent: u8) {
        Self::apply(|s, _| s.acknowledge(percent));
    }

    pub(in crate::pump) fn set_failed() {
        Self::apply(|s, _| s.set_failed());
    }

    pub(in crate::pump) fn calibration(state: u8, sample: &Readback, error: &[u8]) {
        Self::apply(|s, _| s.calibration(state, sample, error));
    }
}
