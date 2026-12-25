//! Host probes for individual clock, gap and frame operations.
use super::{Cycle, MachineSnapshot, MeterView, Record, Recorder, Signals};
#[unsafe(no_mangle)]
extern "C" fn coffee_cycle_stop(c: &Cycle, s: &Signals, start: u64) -> bool {
    c.machine_stop(s, start)
}
#[unsafe(no_mangle)]
extern "C" fn coffee_cycle_sample(c: &mut Cycle, temp: f32, offset: f32) {
    c.sample(temp, offset);
}

#[unsafe(no_mangle)]
extern "C" fn coffee_cycle_drop(
    c: &mut Cycle,
    s: &mut Signals,
    rec: &mut Recorder,
    count: u32,
    at: u64,
) -> bool {
    #[cfg(any(target_arch = "xtensa", feature = "machine-events-host"))]
    let lost = count.wrapping_sub(c.telemetry_dropped_seen);
    let changed = c.dropped(s, rec, count, at);
    #[cfg(any(target_arch = "xtensa", feature = "machine-events-host"))]
    if changed {
        crate::transport::capture::events_adapter::gap(lost, at);
    }
    changed
}
#[unsafe(no_mangle)]
extern "C" fn coffee_telemetry_publish(
    c: &Cycle,
    s: &mut Signals,
    m: &MeterView,
    out: &mut MachineSnapshot,
    at: u64,
) {
    out.publish(c, s, m, at);
}
#[unsafe(no_mangle)]
extern "C" fn coffee_temperature_profile(
    brew: f32,
    steam: f32,
    known: bool,
    mode: bool,
    target: &mut f32,
    offset: &mut f32,
) -> bool {
    let (t, d, active) = crate::temperature::profile(brew, steam, known, mode);
    *target = t;
    *offset = d;
    active
}
#[unsafe(no_mangle)]
extern "C" fn coffee_cycle_gap(c: &mut Cycle, s: &mut Signals, rec: &mut Recorder, at: u64) {
    c.gap(s, rec, at);
}
#[unsafe(no_mangle)]
extern "C" fn coffee_cycle_egress(
    c: &mut Cycle,
    s: &mut Signals,
    rec: &mut Recorder,
    r: &Record,
    at: u64,
) {
    c.egress(s, rec, r, at);
}
#[cfg(feature = "lifecycle-host")]
use super::Recording;

#[cfg(feature = "lifecycle-host")]
#[unsafe(no_mangle)]
extern "C" fn coffee_cycle_drain(c: &mut Cycle, s: &mut Signals, rec: &mut Recording) -> bool {
    c.drain(s, &mut rec.recorder, &mut rec.pending)
}

#[cfg(feature = "lifecycle-host")]
#[unsafe(no_mangle)]
extern "C" fn coffee_cycle_recover(c: &mut Cycle, s: &mut Signals, rec: &mut Recording) {
    c.recover(s, rec)
}

#[unsafe(no_mangle)]
extern "C" fn coffee_cleaning_expire(c: &mut Cycle, now: u64, drained: bool) {
    c.cleaning.advance(now, drained);
}
#[unsafe(no_mangle)]
extern "C" fn coffee_cleaning_buttons(
    c: &mut Cycle,
    s: &mut Signals,
    rec: &mut Recorder,
    pressed: bool,
    steam: bool,
    power_on: bool,
) -> bool {
    c.buttons(s, rec, pressed, steam, power_on)
}
