//! Individual inputs to the production telemetry owner. Host traces can
//! stop between frames, inspect scratch and supply a deterministic clock.
use super::{Record, RxFrame, StopRun, telemetry::State};
use crate::ingress::Channel;
type Clock = extern "C" fn() -> u64;

#[unsafe(no_mangle)]
extern "C" fn coffee_test_telemetry_layout(bytes: usize, cycle: usize, recorder: usize) -> bool {
    size_of::<State>() <= bytes
        && core::mem::offset_of!(State, cycle) == cycle
        && core::mem::offset_of!(State, recording) == recorder
}

#[unsafe(no_mangle)]
extern "C" fn coffee_test_capture(state: &mut State, record: &Record, now: Clock) {
    state.capture(record, || now());
}

#[unsafe(no_mangle)]
extern "C" fn coffee_test_egress(state: &mut State, record: &Record, now: Clock) {
    state.egress(record, || now());
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_feed(
    state: &mut State,
    kind: u8,
    bytes: *const u8,
    len: usize,
    at: u64,
    record: Option<&Record>,
    now: Clock,
) {
    let channel = match kind {
        x if x == Channel::Lcc as u8 => Channel::Lcc,
        x if x == Channel::Gicar as u8 => Channel::Gicar,
        _ => return,
    };
    if bytes.is_null() || len > crate::ingress::CAPTURE_LIMIT {
        return;
    }
    // SAFETY: the trace retains the source for this call.
    let bytes = unsafe { core::slice::from_raw_parts(bytes, len) };
    state.feed(channel, bytes, at, record, || now());
}

#[unsafe(no_mangle)]
extern "C" fn coffee_test_gicar(state: &mut State, frame: &RxFrame, at: u64) -> bool {
    state.gicar(frame, at, None)
}

#[unsafe(no_mangle)]
extern "C" fn coffee_test_lcc(state: &mut State, frame: &RxFrame, at: u64, now: Clock) {
    state.lcc(frame, at, None, || now());
}

#[unsafe(no_mangle)]
extern "C" fn coffee_test_steam_button(state: &mut State, pressed: bool, at: u64) -> bool {
    state.steam_button(pressed, at)
}

#[unsafe(no_mangle)]
extern "C" fn coffee_test_pump_command(state: &mut State, active: bool, at: u64) -> bool {
    state.pump_command(active, at)
}

#[unsafe(no_mangle)]
extern "C" fn coffee_test_stale(state: &mut State, at: u64) -> bool {
    state.stale(at)
}

#[unsafe(no_mangle)]
extern "C" fn coffee_test_drops(state: &mut State, n: u32, at: u64) -> bool {
    state.dropped(n, at)
}

#[unsafe(no_mangle)]
extern "C" fn coffee_test_boundary(state: &mut State, at: u64, run: &StopRun) {
    state.boundary(at, run);
}

#[unsafe(no_mangle)]
extern "C" fn coffee_test_reset_transport(state: &mut State, at: u64) {
    state.reset_transport(at);
}

#[cfg(any(feature = "machine-host", feature = "timer-probe-host"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_live(state: &mut State, now: Clock) {
    state.publish_live(|| now());
}

#[cfg(all(
    feature = "machine-events-host",
    feature = "pump-host",
    not(feature = "pump-api-host")
))]
unsafe extern "C" {
    pub(super) safe fn coffee_uart_startup_prime_cancel();
}

#[cfg(all(feature = "machine-events-host", feature = "pump-host"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_publish(state: &mut State, at: u64) {
    state.publish(at)
}

#[cfg(any(feature = "telemetry-host", feature = "lifecycle-host"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_dispatch(state: &mut State, item: &super::mail::Item) {
    state.dispatch(item);
}
#[cfg(feature = "telemetry-host")]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_scale_loss(state: &mut State) {
    state.scale_loss();
}
#[cfg(feature = "telemetry-host")]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_pressure_loss(state: &mut State) {
    state.pressure_loss();
}
#[cfg(feature = "telemetry-host")]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_idle(state: &mut State, at: u64) {
    state.advance_if_idle(|| at)
}
#[cfg(feature = "telemetry-host")]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_quality(item: &super::mail::Item) -> u32 {
    if let super::mail::Item::Scale(scale) = item {
        u32::from(scale.quality_flags)
    } else {
        u32::MAX
    }
}
#[cfg(feature = "lifecycle-host")]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_recipe_event(item: &super::mail::Item) -> Option<&super::RecipeEvent> {
    match item {
        super::mail::Item::Lifecycle(event, _) => Some(event),
        #[cfg(any(feature = "machine-host", feature = "telemetry-host"))]
        _ => None,
    }
}

#[cfg(all(
    feature = "machine-events-host",
    feature = "pump-host",
    not(feature = "machine-host")
))]
unsafe extern "C" {
    pub(super) safe fn coffee_ble_output_stop_snapshot(out: &mut super::Scale) -> bool;
}

#[cfg(all(feature = "machine-events-host", feature = "pump-host"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_thermal(state: &mut State, at: u64, offset: f32) {
    state.sample_thermal(at, offset)
}

#[cfg(all(feature = "machine-events-host", feature = "pump-host"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_readiness(state: &mut State, at: u64) {
    state.readiness(at)
}

#[cfg(all(feature = "machine-events-host", feature = "pump-host"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_synchronize(state: &mut State, clock: Clock) {
    state.synchronize(|| clock())
}

#[cfg(feature = "telemetry-host")]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_scale_status(state: &mut State, scale: &super::Scale, at: u64) {
    state.recording.recorder.readiness(scale, at)
}
