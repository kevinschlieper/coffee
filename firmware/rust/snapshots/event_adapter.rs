//! The queue copies one fixed-width message by value. Only this module
//! can set its discriminant or access its anonymous unions. Foreign host
//! fixtures must initialize the member selected by the wire tag.
use super::*;
use crate::recorder::constants::*;

// Borrow every large value until the writer has filled the existing slot.
pub(crate) enum ShotPayload<'a> {
    Start,
    Sample,
    Quality,
    Terminal(&'a [u8], &'a Preinfusion),
    Scale(&'a ScaleEvent),
    ScaleUpdate,
    Discard,
    Pressure(&'a PressureEvent),
    Thermal(&'a ThermalSample),
    Profile(&'a TraceEntry),
}

impl ShotEvent {
    pub(crate) fn kind(&self) -> u8 {
        self.kind
    }

    #[inline(always)]
    pub(crate) fn initialize(&mut self, data: ShotPayload<'_>) {
        use ShotPayload::*;
        *self = Self::EMPTY;
        self.kind = match data {
            Start => EVENT_START,
            Sample => EVENT_SAMPLE,
            Quality => EVENT_QUALITY,
            Terminal(message, preinfusion) => {
                let mut reason = [0; 64];
                copy_text(&mut reason, message);
                self.payload.stop_reason = reason;
                self.detail.preinfusion = *preinfusion;
                EVENT_TERMINAL
            }
            Scale(sample) => {
                self.payload.scale = *sample;
                EVENT_SCALE
            }
            ScaleUpdate => EVENT_SCALE_UPDATE,
            Discard => EVENT_DISCARD,
            Pressure(sample) => {
                self.pressure = *sample;
                EVENT_PRESSURE
            }
            Thermal(sample) => {
                self.payload.thermal = *sample;
                EVENT_THERMAL
            }
            Profile(entry) => {
                self.detail.profile = *entry;
                EVENT_PROFILE
            }
        };
    }
}

// SAFETY: each accessor checks the tag before borrowing or copying exactly
// the initialized member. An unrecognized or empty message yields no loan.
impl ShotEvent {
    #[cfg(any(target_arch = "xtensa", feature = "sqlite-host"))]
    pub(crate) fn thermal_sample(&self) -> Option<&ThermalSample> {
        if self.kind != EVENT_THERMAL {
            return None;
        }
        Some(unsafe { &self.payload.thermal })
    }
    #[cfg(any(target_arch = "xtensa", feature = "sqlite-host"))]
    pub(crate) fn scale_sample(&self) -> Option<&ScaleEvent> {
        if self.kind != EVENT_SCALE {
            return None;
        }
        Some(unsafe { &self.payload.scale })
    }
    #[cfg(any(
        target_arch = "xtensa",
        feature = "sqlite-host",
        feature = "event-host"
    ))]
    pub(crate) fn terminal(&self) -> Option<(&[u8; 64], &Preinfusion)> {
        if self.kind != EVENT_TERMINAL {
            return None;
        }
        Some(unsafe { (&self.payload.stop_reason, &self.detail.preinfusion) })
    }
    #[cfg(any(target_arch = "xtensa", feature = "sqlite-host"))]
    pub(crate) fn profile_entry(&self) -> Option<TraceEntry> {
        if self.kind != EVENT_PROFILE {
            return None;
        }
        Some(unsafe { self.detail.profile })
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub extern "C" fn coffee_shot_event_has_minimum_duration(event: Option<&ShotEvent>) -> bool {
    event.is_some_and(ShotEvent::observed_duration)
}
