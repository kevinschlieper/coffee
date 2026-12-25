//! Only the reason name crosses into the workspace. The host comparison
//! ABI borrows a separate model and fit workspace for each replay.
use crate::thermal;

#[unsafe(no_mangle)]
pub extern "C" fn coffee_thermal_fit_reason_name(reason: u8) -> *const core::ffi::c_char {
    thermal::reason_name(reason).as_ptr()
}

#[cfg(not(target_arch = "xtensa"))]
mod host {
    use crate::snapshots::{ModelFit as Fit, ThermalSample as Sample};
    use crate::thermal::{Workspace, live::*, trial::*};
    use core::mem::MaybeUninit;
    #[unsafe(no_mangle)]
    pub extern "C" fn coffee_temperature_model_fit_reset(
        out: Option<&mut MaybeUninit<Workspace>>,
        delay: u32,
        request: u64,
    ) {
        let Some(out) = out else { return };
        // The accumulator and its ring consist exclusively of numbers.
        let w = unsafe {
            out.as_mut_ptr().write_bytes(0, 1);
            out.assume_init_mut()
        };
        w.configure(delay, request);
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn coffee_temperature_model_fit_observe(
        w: Option<&mut Workspace>,
        at: u64,
        s: Option<&Sample>,
    ) {
        if let (Some(w), Some(s)) = (w, s) {
            observe(w, at, s);
        }
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn coffee_temperature_model_fit_finish(
        w: Option<&Workspace>,
        fit: Option<&mut Fit>,
    ) -> bool {
        if let (Some(w), Some(fit)) = (w, fit) {
            finish(w, fit)
        } else {
            false
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn coffee_thermal_update(
        m: &mut Model,
        now: u64,
        sensor_at: u64,
        temperature: f32,
        heater: f32,
        water: f32,
        heater_valid: bool,
        water_valid: bool,
    ) {
        update(
            m,
            now,
            sensor_at,
            temperature,
            Drive {
                heater,
                water,
                heater_valid,
                water_valid,
            },
        )
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn coffee_thermal_history_value(
        m: &Model,
        at: u64,
        heater: bool,
        fallback: f32,
        out: &mut MaybeUninit<f32>,
    ) -> bool {
        if !m.has_history() {
            return false;
        }
        let value = m.interpolate(at, heater);
        out.write(value.unwrap_or(fallback));
        value.is_some()
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn coffee_thermal_coast(
        model: Option<&Model>,
        now: u64,
        peak: Option<&mut MaybeUninit<f32>>,
        end: Option<&mut MaybeUninit<f32>>,
    ) -> bool {
        let (Some(m), Some(peak)) = (model, peak) else {
            return false;
        };
        if let Some((value, final_temperature)) = coast(m, now) {
            if let Some(out) = end {
                out.write(final_temperature);
            }
            peak.write(value);
            return true;
        }
        false
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn coffee_thermal_project(
        model: Option<&mut Model>,
        now: u64,
        start: u64,
        end: u64,
    ) -> f32 {
        let Some(m) = model else { return f32::NAN };
        project(m, now, start, end)
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn coffee_thermal_feedforward(
        model: Option<&Model>,
        now: u64,
        start: u64,
        end: u64,
    ) -> f32 {
        let Some(m) = model else { return 0.0 };
        feedforward(m, now, start, end)
    }
}
