//! Synchronous handoffs for the native parser and meter fixtures.
use crate::{
    ingress::{Channel, Frames},
    meter::{self, History},
    snapshots::{MeterTurn, MeterView, RxFrame},
};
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
    let channel = match channel {
        x if x == Channel::Lcc as u8 => Channel::Lcc,
        x if x == Channel::Gicar as u8 => Channel::Gicar,
        _ => return frames.discard(out),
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
