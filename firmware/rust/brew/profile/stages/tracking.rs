//! Keep pressure prediction separate from actuation. Looking ahead at a
//! ramp must never advance a stage or consume a pressure sample.
#![forbid(unsafe_code)]
use super::{
    Calibration, DRIVE, FLOW, HOLD, Model, Observation, PRESSURE, SHOT_TIME, STAGE_TIME, Stage,
    State, TIME, seconds,
};

const GAP: u64 = 300_000;
const HORIZON: f32 = 0.5;
const GAIN: f32 = 0.621500;

#[cfg_attr(not(target_arch = "xtensa"), repr(C))]
pub(crate) struct Forecast {
    slope: f32,
    pub(crate) pressure: f32,
    pub(crate) target: f32,
    base: f32,
    pub(crate) ramp: bool,
}

const _: () = assert!(size_of::<Forecast>() == 20);

pub(crate) fn bloom_drive(drive: &mut f32, last: &mut u64, error: f32, at: u64, floor: f32) -> f32 {
    if *last == 0 {
        *drive = floor;
    } else if at > *last {
        *drive += 12.0 * seconds(*last, at) * error;
    }
    if at > *last {
        *last = at;
    }
    *drive = bound(*drive, floor, 100.0);
    *drive
}

// A measured drive can temporarily lie below the calibrated floor.
fn bound(value: f32, low: f32, high: f32) -> f32 {
    if value < low {
        low
    } else if value > high {
        high
    } else {
        value
    }
}

impl Default for Forecast {
    fn default() -> Self {
        Self {
            slope: f32::NAN,
            pressure: f32::NAN,
            target: f32::NAN,
            base: f32::NAN,
            ramp: false,
        }
    }
}

pub(crate) fn forecast(s: &State, stage: &Stage, o: &Observation, at: u64, f: &mut Forecast) {
    if stage.pump != PRESSURE || !o.pressure.is_finite() {
        return;
    }
    let previous = s.pressure_at;
    if previous != 0 && at > previous && at - previous <= GAP {
        f.slope = (o.pressure - s.pressure) / seconds(previous, at);
    }
    if stage.curve == HOLD
        || !matches!(stage.axis, STAGE_TIME | SHOT_TIME)
        || !s.anchor.is_finite()
        || at < s.start
    {
        return;
    }
    let position = seconds(
        if stage.axis == STAGE_TIME {
            s.start
        } else {
            s.shot
        },
        at,
    );
    if position >= stage.span {
        return;
    }
    f.ramp = true;
    if !f.slope.is_finite() || !o.drive.is_finite() || !o.water.is_finite() {
        return;
    }
    // 500 ms response fit in tools/fit_pressure_response.py.
    f.base = 0.270630 + 0.816053 * o.pressure + 0.095425 * f.slope;
    f.pressure = f.base + GAIN * o.water;
    f.target = stage.curve(s.anchor, position + HORIZON);
}

impl State {
    fn pressure_drive(
        &mut self,
        model: &Model,
        f: &Forecast,
        mut target: f32,
        pressure: f32,
        at: u64,
        current: f32,
    ) -> f32 {
        let previous = self.pressure_at;
        if at <= previous {
            return self.drive;
        }
        self.pressure_at = at;
        self.pressure = pressure;
        let zero = model.zero_flow_drive();
        let floor = if zero < 100 { f32::from(zero) } else { 0.0 };
        let fill_end = 0.5f32.min(target * 0.25);
        if previous == 0 {
            if self.seed == 0 {
                return current;
            }
            self.seed = 0;
            self.filling = (pressure < fill_end && model.flow_valid != 0 && zero < 100) as u8;
            if self.filling != 0 {
                return floor + 10.0;
            }
            let seed = model.pressure_drive(target * 1000.0);
            return if seed.is_finite() { seed } else { current };
        }
        if self.filling != 0 && pressure < fill_end {
            return self.drive;
        }
        self.filling = 0;
        let mut expected = pressure;
        if f.slope.is_finite() {
            expected += HORIZON * f.slope;
        }
        if f.pressure.is_finite() {
            expected += 0.5 * (f.pressure - expected).clamp(-1.0, 1.0);
            target = f.target;
        }
        let rate = (12.0 * (target - expected)).clamp(-20.0, 12.0);
        let dt = seconds(previous, at).min(seconds(0, GAP));
        // Avoid integrating past a delayed acknowledgement on rising drive.
        let mut drive = self.drive;
        if rate > 0.0 {
            drive = floor.max(drive.min(current + 0.5));
        }
        bound(drive + rate * dt, drive.min(floor), 100.0)
    }
}

pub(crate) fn drive(
    stage: &Stage,
    s: &mut State,
    o: &Observation,
    at: u64,
    desired: u8,
    calibration: &Calibration,
    target: f32,
    f: &Forecast,
) -> f32 {
    let fallback = f32::from(desired);
    if stage.pump == super::super::OFF {
        return 0.0;
    }
    if !target.is_finite() {
        return fallback;
    }
    if stage.pump == DRIVE {
        return target;
    }
    if stage.pump == TIME && target == 0.0 {
        return 0.0;
    }
    if !o.pressure.is_finite() {
        s.pressure_at = 0;
        return fallback;
    }
    if matches!(stage.pump, FLOW | TIME) {
        if target == 0.0 {
            return 0.0;
        }
        let drive = calibration.target_drive(target);
        return if drive.is_finite() { drive } else { fallback };
    }
    let current = if o.drive.is_finite() {
        o.drive
    } else {
        fallback
    };
    let mut drive = s.pressure_drive(calibration.model, f, target, o.pressure, at, current);
    if stage.limited != 0 {
        let ceiling = calibration.target_drive(stage.limit);
        if !ceiling.is_finite() {
            return fallback;
        }
        drive = drive.min(ceiling);
    }
    s.drive = drive.clamp(0.0, 100.0);
    s.drive
}

pub(crate) fn shadow_drive(stage: &Stage, calibration: &Calibration, f: &Forecast) -> f32 {
    if !f.ramp || !f.pressure.is_finite() {
        return f32::NAN;
    }
    let mut required = 0.0f32.max((f.target - f.base) / GAIN);
    if stage.limited != 0 {
        required = required.min(stage.limit);
    }
    calibration.target_drive(required)
}
