//! The queue and the recording state have one consumer. A turn accepts
//! at most one input. All waits happen outside machine critical sections.
#![forbid(unsafe_code)]
fn wait_ms(now: u64, rise: u64, chord: u64) -> u32 {
    if rise == 0 {
        return 100;
    }
    let Some(deadline) = rise.checked_add(chord).and_then(|n| n.checked_add(1)) else {
        return 100;
    };
    deadline.saturating_sub(now).min(100_000).div_ceil(1000) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qualification_wait_is_strict_and_bounded() {
        assert_eq!(wait_ms(2000, 1000, 1000), 1);
        assert_eq!(wait_ms(2001, 1000, 1000), 0);
        assert_eq!(wait_ms(1, 0, 0), 100);
        assert_eq!(wait_ms(1, u64::MAX, 45), 100);
        assert_eq!(wait_ms(1, 10, 500_000), 100);
    }
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
use super::{bridge, mail::Item, mail_adapter as io, telemetry::State};
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
use crate::pump::state::Access;

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
fn now() -> u64 {
    bridge::coffee_record_clock()
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
impl State {
    pub(super) fn start(&mut self) {
        self.cycle.brew_active = -1;
        self.cycle.brew_input_active = -1;
        self.cycle.sensor_c = f32::NAN;
        self.cycle.sample(f32::NAN, f32::NAN);
        self.meter.initialize();
        io::milestone(c"telemetry_task_enter", c"enter");
        self.readiness(now());
        io::milestone(c"telemetry_worker_ready", c"ok");
    }

    fn capture_losses(&mut self) {
        let mut count = 0;
        crate::inbox_adapter::locked(|ledger| count = ledger.captures());
        self.dropped(count, now());
    }

    #[inline(never)]
    fn settle(&mut self) {
        if io::depth() <= 0 {
            self.cycle.cleaning.advance(now(), true);
        }
        let rec = &mut self.recording;
        self.cycle
            .drain(&mut self.input, &mut rec.recorder, &mut rec.pending);
        self.cycle.recover(&mut self.input, rec);
        self.scale_loss();
        self.pressure_loss();
        self.advance_if_idle(now);
        self.capture_losses();
    }

    #[inline(never)]
    pub(super) fn turn(&mut self, slot: &mut core::mem::MaybeUninit<Item>) {
        let cleaning = &self.cycle.cleaning;
        let rise = if cleaning.active != 0 {
            0
        } else {
            cleaning.brew_rise_us
        };
        let wait = wait_ms(now(), rise, crate::brew::input::GESTURE_WINDOW);
        let received = io::receive(slot, wait);
        // Revoke stale authority even on timeout. A queued machine edge
        // can still qualify the chord, so dispatch before expiring it.
        self.synchronize(now);
        self.capture_losses();
        if let Some(item) = received {
            self.dispatch(item);
        }
        self.settle();
        self.publish(now());
        self.publish_live(now);
        let at = now();
        let wake = Access::enter().idle(&self.input, at);
        if wake {
            crate::pump::state::notify_worker();
        }
    }
}
