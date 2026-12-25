//! Pump curve interpolation and pressure-limited drive estimates.
#![forbid(unsafe_code)]
use super::Model;
use crate::math::{expf, powf};

impl Model {
    pub(super) fn valid(&self) -> bool {
        self.flow_valid == 1 && self.pressure_valid == 1
    }

    pub(super) fn flow_at(&self, drive: f32) -> f32 {
        if self.flow_valid == 0 || !drive.is_finite() {
            return f32::NAN;
        }
        if drive <= 0.0 {
            return 0.0;
        }
        let drive = if drive > 100.0 { 100.0 } else { drive };
        let mut previous = 0u16;
        let mut previous_drive = 0.0;
        for &measured in &self.flow {
            let point = previous_drive + 10.0;
            let value = measured.max(previous);
            if drive <= point {
                let fraction = (drive - previous_drive) / 10.0;
                return (f32::from(previous) + fraction * f32::from(value - previous)) / 100.0;
            }
            previous_drive = point;
            previous = value;
        }
        f32::from(previous) / 100.0
    }

    pub(super) fn inverse(&self, target: f32, pressure: bool) -> f32 {
        let (curve, valid, scale) = if pressure {
            (&self.pressure, self.pressure_valid, 1.0)
        } else {
            (&self.flow, self.flow_valid, 100.0)
        };
        if valid == 0 || !target.is_finite() {
            return f32::NAN;
        }
        if target <= 0.0 {
            return 0.0;
        }
        let mut previous = 0u16;
        let mut drive = 0.0;
        let mut highest = 0.0;
        for &measured in curve {
            let value = previous.max(measured);
            if value > previous {
                highest = drive + 10.0;
            }
            let point = f32::from(value) / scale;
            if point >= target {
                let base = f32::from(previous) / scale;
                if point <= base {
                    return drive;
                }
                let fraction = (target - base) / (point - base);
                return drive + fraction * 10.0;
            }
            previous = value;
            drive += 10.0;
        }
        if pressure { highest } else { 100.0 }
    }

    pub(super) fn ceiling(&self) -> i32 {
        if self.pressure_valid == 0 {
            return 0;
        }
        let mut maximum = 0;
        for &v in &self.pressure {
            maximum = maximum.max(v);
        }
        i32::from(maximum)
    }
}

fn accepts(m: &Model, pressure: f32, exponent: f32, coefficient: f32) -> bool {
    m.valid()
        && pressure.is_finite()
        && (0.1..=10.0).contains(&exponent)
        && (0.0..=2.0).contains(&coefficient)
}

fn factor(pressure: f32, coefficient: f32) -> f32 {
    let bar = if pressure > 0.0 {
        pressure / 1000.0
    } else {
        0.0
    };
    expf(-coefficient * bar)
}

impl Model {
    pub(crate) fn pressure_drive(&self, pressure: f32) -> f32 {
        self.inverse(pressure, true)
    }
    pub(crate) fn zero_flow_drive(&self) -> u8 {
        if self.flow_valid == 0 {
            return 0;
        }
        let mut drive = 0;
        for &point in &self.flow {
            if point != 0 {
                break;
            }
            drive += 10;
        }
        drive
    }

    pub(crate) fn predict(
        &self,
        drive: f32,
        pressure: f32,
        exponent: f32,
        coefficient: f32,
    ) -> f32 {
        if !accepts(self, pressure, exponent, coefficient) {
            return f32::NAN;
        }
        let free = self.flow_at(drive);
        let maximum = self.flow_at(100.0);
        if !free.is_finite() || maximum <= 0.0 {
            return f32::NAN;
        }
        if free <= 0.0 {
            return 0.0;
        }
        let ratio = free / maximum;
        let normalized = if ratio < 1.0 { ratio } else { 1.0 };
        maximum * powf(normalized, exponent) * factor(pressure, coefficient)
    }

    pub(crate) fn target_drive(
        &self,
        target: f32,
        pressure: f32,
        exponent: f32,
        coefficient: f32,
    ) -> f32 {
        if !target.is_finite() || !accepts(self, pressure, exponent, coefficient) {
            return f32::NAN;
        }
        if target <= 0.0 {
            return 0.0;
        }
        let maximum = self.flow_at(100.0);
        if maximum <= 0.0 {
            return f32::NAN;
        }
        let limit = maximum * factor(pressure, coefficient);
        if limit <= 0.0 {
            return 100.0;
        }
        let ratio = target / limit;
        if ratio >= 1.0 {
            return 100.0;
        }
        let required = maximum * powf(ratio, 1.0 / exponent);
        self.inverse(required, false)
    }

    pub(crate) fn pressure_limit(&self, configured: u16) -> i32 {
        let configured = i32::from(configured);
        let mut limit = self.ceiling();
        if limit <= 0 {
            return configured;
        }
        // Only the trailing run of points near the ceiling counts.
        if i32::from(self.pressure[8]) + 100 >= limit && i32::from(self.pressure[9]) + 100 >= limit
        {
            limit -= 500;
        }
        limit.min(configured).max(1)
    }
}
