//! Synchronous handoffs for the native parser and meter fixtures.
use crate::{
    ingress::{Channel, Frames},
    meter::{self, History},
    snapshots::{MeterTurn, MeterView, RxFrame},
};

fn decode_channel(value: u8) -> Option<Channel> {
    [Channel::Lcc, Channel::Gicar]
        .into_iter()
        .find(|c| *c as u8 == value)
}

#[cfg(feature = "machine-events-host")]
#[unsafe(no_mangle)]
pub(crate) extern "C" fn coffee_machine_event_frame(
    frame: &RxFrame,
    kind: u8,
    record: Option<&crate::transport::capture::Record>,
) {
    if let Some(channel) = decode_channel(kind) {
        crate::transport::capture::events_adapter::frame(frame, channel, record);
    }
}

/// # Safety
/// The sole telemetry consumer supplies an exclusive prefix buffer and
/// detached result. A nonempty capture is readable for the supplied length
/// and does not overlap either buffer. No pointer survives the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_telemetry_next(
    frames: &mut Frames,
    out: &mut RxFrame,
    at: u64,
    bytes: *const u8,
    length: usize,
    channel: u8,
) {
    let Some(channel) = decode_channel(channel) else {
        return frames.discard(out);
    };
    if bytes.is_null() || length > crate::ingress::CAPTURE_LIMIT {
        return frames.discard(out);
    }
    // SAFETY: the capture is borrowed only while consuming this prefix.
    frames.next(
        out,
        at,
        unsafe { core::slice::from_raw_parts(bytes, length) },
        channel,
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_telemetry_observe(
    h: &mut History,
    v: &mut MeterView,
    t: &MeterTurn,
) -> bool {
    meter::observe(h, v, t)
}
