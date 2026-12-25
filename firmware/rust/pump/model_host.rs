//! The C++ comparison harness can also supply a missing model.
use super::Model;

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_model_valid(m: Option<&Model>) -> bool {
    m.is_some_and(Model::valid)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_model_zero_flow_drive(m: &Model) -> u8 {
    m.zero_flow_drive()
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_model_flow_at(m: Option<&Model>, drive: f32) -> f32 {
    m.map_or(f32::NAN, |m| m.flow_at(drive))
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_model_pressure_drive(m: Option<&Model>, pressure: f32) -> f32 {
    m.map_or(f32::NAN, |m| m.pressure_drive(pressure))
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_model_inverse_flow(m: Option<&Model>, target: f32) -> f32 {
    m.map_or(f32::NAN, |m| m.inverse(target, false))
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_model_max_flow(m: Option<&Model>) -> f32 {
    coffee_pump_flow_model_flow_at(m, 100.0)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_model_predict(
    m: Option<&Model>,
    drive: f32,
    pressure: f32,
    exponent: f32,
    coefficient: f32,
) -> f32 {
    m.map_or(f32::NAN, |m| {
        m.predict(drive, pressure, exponent, coefficient)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_model_target_drive(
    m: Option<&Model>,
    target: f32,
    pressure: f32,
    exponent: f32,
    coefficient: f32,
) -> f32 {
    m.map_or(f32::NAN, |m| {
        m.target_drive(target, pressure, exponent, coefficient)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_model_estimated_opv_mbar(m: Option<&Model>) -> i32 {
    m.map_or(0, Model::ceiling)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_model_effective_pressure_limit_mbar(
    m: Option<&Model>,
    configured: u16,
) -> i32 {
    m.map_or(i32::from(configured), |m| m.pressure_limit(configured))
}
