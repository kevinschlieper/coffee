//! Interpolate the monotone envelope of the two measured pump curves.
//! A pressure plateau saturates at its first drive. A requested flow above
//! the achievable maximum instead uses the entire drive range.
mod buffer_adapter;
mod controller;
#[cfg(not(target_arch = "xtensa"))]
mod controller_host;
pub(crate) mod learn;
#[cfg(not(target_arch = "xtensa"))]
mod learn_host;
mod link;
#[cfg(any(
    target_arch = "xtensa",
    feature = "dimmer-host",
    feature = "machine-host"
))]
mod port;
#[cfg(any(
    target_arch = "xtensa",
    feature = "dimmer-host",
    feature = "machine-host"
))]
mod port_adapter;
mod readings_adapter;
pub(crate) mod state;
#[cfg(any(target_arch = "xtensa", feature = "sqlite-host"))]
pub(crate) mod wire;

#[derive(Copy, Clone, PartialEq)]
#[repr(C)]
pub struct Settings {
    enabled: u8,
    delay: u16,
    exponent: f32,
    coefficient: f32,
    rate: f32,
    noise: f32,
    window: u8,
    max_pressure: u16,
    handoff_pressure: u16,
}

#[derive(Default, Clone, Copy)]
#[repr(C)]
pub struct Error {
    log_ratio: f32,
    variance: f32,
    received: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: 1,
            delay: 2750,
            exponent: 1.7822627,
            coefficient: 0.1591696,
            rate: 0.1,
            noise: 0.08,
            window: 10,
            max_pressure: 9000,
            handoff_pressure: 4000,
        }
    }
}

impl Settings {
    fn valid(&self) -> bool {
        self.enabled <= 1
            && self.delay <= 5000
            && (0.1..=10.0).contains(&self.exponent)
            && (0.0..=2.0).contains(&self.coefficient)
            && (0.0..=1.0).contains(&self.rate)
            && (0.005..=1.0).contains(&self.noise)
            && (1..=10).contains(&self.window)
            && (1000..=12000).contains(&self.max_pressure)
            && (500..=12000).contains(&self.handoff_pressure)
    }
}

#[derive(Default, Clone, Copy)]
#[repr(C)]
pub struct Model {
    pub(crate) flow_valid: u8,
    pressure_valid: u8,
    flow: [u16; 10],
    pressure: [u16; 10],
}

const _: () = assert!(size_of::<Model>() == 42);

mod model;
#[cfg(not(target_arch = "xtensa"))]
mod model_host;
