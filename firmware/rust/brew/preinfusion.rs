//! Pressure acquisition and the two optional bloom phases.
#![forbid(unsafe_code)]
use core::mem::MaybeUninit;

const ACQUIRE: u8 = 1;
pub(crate) const BLOOM: u8 = 2;
pub(crate) const BREW: u8 = 3;
pub(crate) const FAILED: u8 = 4;
pub(crate) const PRESSURIZED: u8 = 5;
const MISSING: u8 = 1;
const TIMEOUT: u8 = 2;

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Controller {
    pub(crate) enabled: u8,
    pub(crate) phase: u8,
    pub(crate) reason: u8,
    pub(crate) stop_failed: u8,
    stop_issued: u8,
    pub(crate) percent: u8,
    pub(crate) pressure: u16,
    pub(crate) generation: u32,
    pub(crate) deadline: u64,
    pressurized_until: u64,
    bloom_until: u64,
    pub(crate) bloom_start: u64,
    pub(crate) bloom_end: u64,
    pub(crate) brew_start: u64,
    pub(crate) drive_at: u64,
    pub(crate) drive: f32,
    pub(crate) zero_flow: u8,
}
const _: () = {
    assert!(size_of::<Controller>() == 80);
    assert!(core::mem::offset_of!(Controller, deadline) == 16);
};

impl Controller {
    pub(crate) fn fail(&mut self, reason: u8) -> bool {
        if self.enabled == 0 || matches!(self.phase, FAILED | BREW) || !(1..=4).contains(&reason) {
            return false;
        }
        self.phase = FAILED;
        self.reason = reason;
        true
    }

    fn bloom(&mut self, now: u64, end: u64) -> bool {
        self.phase = BLOOM;
        self.bloom_start = now;
        self.bloom_until = end;
        true
    }
}

impl Controller {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn begin(
        out: &mut MaybeUninit<Self>,
        enabled: bool,
        percent: u8,
        pressure: u16,
        bloom: f32,
        start: u64,
        pressurized: f32,
        abort: f32,
    ) -> Option<&mut Self> {
        if start == 0
            || !(1..=100).contains(&percent)
            || !(100..=11000).contains(&pressure)
            || !(0.1..=30.0).contains(&bloom)
            || !(0.0..=30.0).contains(&pressurized)
        {
            return None;
        }
        // Initialize the destination itself, including ABI padding. An
        // invalid request leaves it untouched. Clock overflow clears it.
        let c = Self::init(out);
        if !enabled {
            return Some(c);
        }
        let deadline = start.checked_add((abort * 1_000_000.0) as u64)?;
        c.enabled = 1;
        c.phase = ACQUIRE;
        c.percent = percent;
        c.pressure = pressure;
        c.deadline = deadline;
        Some(c)
    }
}

fn until(now: u64, duration: f32) -> Option<u64> {
    // Duration was admitted in [0,30] seconds, including fractional seconds.
    now.checked_add(u64::from((duration * 1_000_000.0 + 0.5) as u32))
}

impl Controller {
    pub(crate) fn stop_request_failed(&mut self) {
        if self.enabled != 0 && self.phase == FAILED {
            self.stop_failed = 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn observe(
        &mut self,
        active: bool,
        now: u64,
        valid: bool,
        fresh: bool,
        pressure: i32,
        bloom: f32,
        pressurized: f32,
    ) -> bool {
        if self.enabled == 0 || now == 0 {
            return false;
        }
        if !active {
            if self.phase == BLOOM && self.bloom_end == 0 {
                self.bloom_end = now;
            }
            return false;
        }
        match self.phase {
            ACQUIRE if !valid || !fresh => self.fail(MISSING),
            // A sample reaching the threshold right at the deadline wins.
            ACQUIRE if pressure >= i32::from(self.pressure) => {
                let (Some(end), Some(pressurized_end)) =
                    (until(now, bloom), until(now, pressurized))
                else {
                    return self.fail(TIMEOUT);
                };
                if pressurized_end > now {
                    self.phase = PRESSURIZED;
                    self.pressurized_until = pressurized_end;
                    self.bloom_until = 0;
                    true
                } else {
                    self.bloom(now, end)
                }
            }
            ACQUIRE if now >= self.deadline => self.fail(TIMEOUT),
            PRESSURIZED if now >= self.pressurized_until => {
                let Some(end) = until(now, bloom) else {
                    return self.fail(TIMEOUT);
                };
                self.bloom(now, end)
            }
            BLOOM if now >= self.bloom_until => {
                self.bloom_end = now;
                self.brew_start = now;
                self.phase = BREW;
                true
            }
            _ => false,
        }
    }
}
