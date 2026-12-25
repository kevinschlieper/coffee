//! One bounded, copying RTOS queue. Each item contains its entire payload.
//! The producer never publishes a pointer to a capture or client buffer.
#![forbid(unsafe_code)]
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
use super::Record;
#[cfg(any(target_arch = "xtensa", feature = "telemetry-host"))]
use super::{PressureEvent, ScaleEvent};
#[cfg(any(target_arch = "xtensa", feature = "lifecycle-host"))]
use super::{RecipeEvent, TraceEntry};
use super::{mail_adapter as io, telemetry::State};

#[cfg(any(target_arch = "xtensa", feature = "lifecycle-host"))]
#[derive(Clone, Copy)]
pub(super) enum Detail {
    Trace(TraceEntry),
    Reason([u8; 64]),
}

#[derive(Clone, Copy)]
pub(super) enum Item {
    #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
    Capture(Record),
    #[cfg(any(target_arch = "xtensa", feature = "telemetry-host"))]
    Scale(ScaleEvent),
    #[cfg(any(target_arch = "xtensa", feature = "telemetry-host"))]
    Pressure(PressureEvent),
    #[cfg(any(target_arch = "xtensa", feature = "lifecycle-host"))]
    Lifecycle(RecipeEvent, Detail),
    #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
    Profile(u64, [u8; 33], TraceEntry),
}

// Bound every send frame and the queue allocation, even if an event grows.
const _: () = assert!(size_of::<Item>() <= 320 && align_of::<Item>() <= 8);

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
#[inline(never)]
pub(crate) fn capture(record: &Record) -> Option<(bool, u32)> {
    let mut depth = 0;
    io::offer(&Item::Capture(*record), Some(&mut depth)).map(|sent| (sent, depth))
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) fn trace(at: u64, shot: &[u8; 33], point: &TraceEntry) {
    // Best effort, as for the original transition trace.
    io::offer(&Item::Profile(at, *shot, *point), None);
}

#[cfg(any(target_arch = "xtensa", feature = "telemetry-host"))]
pub(crate) struct ScaleBuffer(Item);

#[cfg(any(target_arch = "xtensa", feature = "telemetry-host"))]
impl ScaleBuffer {
    pub(crate) const fn new() -> Self {
        Self(Item::Scale(ScaleEvent::EMPTY))
    }

    pub(crate) fn send(&mut self, event: &ScaleEvent, depth: &mut u32) -> bool {
        self.0 = Item::Scale(*event);
        // The RTOS copies the item before the buffer can be reused.
        io::offer(&self.0, Some(depth)) == Some(true)
    }
}

#[cfg(any(target_arch = "xtensa", feature = "telemetry-host"))]
pub(crate) fn send_pressure(e: &PressureEvent, depth: &mut u32) -> bool {
    io::offer(&Item::Pressure(*e), Some(depth)) == Some(true)
}

#[cfg(any(target_arch = "xtensa", feature = "lifecycle-host"))]
pub(crate) fn lifecycle(
    e: &RecipeEvent,
    reason: &[u8; 64],
    trace: Option<&TraceEntry>,
    depth: &mut u32,
) -> bool {
    let detail = match trace {
        Some(point) => Detail::Trace(*point),
        None => Detail::Reason(*reason),
    };
    io::offer(&Item::Lifecycle(*e, detail), Some(depth)) == Some(true)
}

#[cfg(any(target_arch = "xtensa", feature = "lifecycle-host"))]
pub(super) fn waiting() -> bool {
    io::depth() > 0
}

impl State {
    pub(super) fn dispatch(&mut self, item: &Item) {
        match item {
            #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
            Item::Capture(r) => self.capture(r, || super::bridge::coffee_record_clock()),
            #[cfg(any(target_arch = "xtensa", feature = "telemetry-host"))]
            Item::Scale(scale) => {
                crate::inbox::SCALE.release();
                self.cycle.scale(&mut self.recording.recorder, scale, false);
            }
            #[cfg(any(target_arch = "xtensa", feature = "telemetry-host"))]
            Item::Pressure(pressure) => {
                crate::inbox::PRESSURE.release();
                self.cycle
                    .pressure(&mut self.recording.recorder, pressure, false);
            }
            #[cfg(any(target_arch = "xtensa", feature = "lifecycle-host"))]
            Item::Lifecycle(e, detail) => {
                let (trace, reason) = match detail {
                    Detail::Trace(point) => (Some(point), None),
                    Detail::Reason(text) => (None, Some(text)),
                };
                self.cycle
                    .event(&mut self.input, &mut self.recording, e, trace, reason);
            }
            #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
            Item::Profile(at, id, point) => {
                self.recording.recorder.profile_transition(id, *at, point)
            }
        }
    }

    #[cfg(any(target_arch = "xtensa", feature = "telemetry-host"))]
    pub(super) fn scale_loss(&mut self) {
        let mut event = ScaleEvent::EMPTY;
        let mut lost = false;
        crate::inbox_adapter::locked(|q| lost = q.take_scale(&mut event));
        if lost {
            self.cycle.scale(&mut self.recording.recorder, &event, true);
        }
    }

    #[cfg(any(target_arch = "xtensa", feature = "telemetry-host"))]
    pub(super) fn pressure_loss(&mut self) {
        let mut event = PressureEvent::EMPTY;
        let mut lost = false;
        crate::inbox_adapter::locked(|q| lost = q.take_pressure(&mut event));
        if lost {
            self.cycle
                .pressure(&mut self.recording.recorder, &event, true);
        }
    }

    #[cfg(any(target_arch = "xtensa", feature = "telemetry-host"))]
    pub(super) fn advance_if_idle(&mut self, clock: impl Fn() -> u64) {
        // Recheck after recovery. A newly queued machine event can still
        // change the ordering of scale and pressure samples.
        if io::depth() == 0 {
            self.recording.recorder.advance_scale_watermark(clock());
            self.recording.recorder.flush_pending_pressure(clock());
        }
    }
}
