//! C parity fixtures drive the same sample and advertisement owners.
#[cfg(feature = "sensor-host")]
use super::quality;
use super::samples::*;
#[cfg(feature = "sensor-host")]
use crate::recorder::constants::SCALE_QUALITY;
use core::mem::MaybeUninit;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_scale_decode_frame(
    bytes: *const u8,
    len: usize,
    out: Option<&mut MaybeUninit<Decoded>>,
) -> bool {
    let Some(out) = out else {
        return false;
    };
    // Only form an array reference after the foreign caller reports a full frame.
    let sample = if len == FRAME_BYTES {
        unsafe { bytes.cast::<[u8; FRAME_BYTES]>().as_ref() }.and_then(decode)
    } else {
        None
    };
    out.write(sample.unwrap_or_default());
    sample.is_some()
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_processor_init(p: Option<&mut MaybeUninit<Processor>>) {
    if let Some(p) = p {
        p.write(Processor::default());
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_processor_new_generation(p: Option<&mut Processor>) -> u32 {
    p.map_or(0, Processor::new_generation)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_processor_process_one(
    processor: Option<&mut Processor>,
    frame: Option<&RawFrame>,
    lost: u32,
    out: Option<&mut MaybeUninit<Snapshot>>,
) -> i32 {
    let (Some(p), Some(frame)) = (processor, frame) else {
        return INVALID;
    };
    let result = p.process(frame, lost);
    if let Some(out) = out {
        out.write(*p.latest());
    }
    result
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_scale_processor_process(
    p: Option<&mut Processor>,
    frames: *const RawFrame,
    count: usize,
    lost: u32,
) {
    let Some(p) = p else {
        return;
    };
    if frames.is_null() {
        return;
    }
    // The manager owns the detached input batch for the duration of this call.
    for frame in unsafe { core::slice::from_raw_parts(frames, count) } {
        p.process(frame, lost);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_processor_snapshot(
    p: Option<&Processor>,
    out: Option<&mut MaybeUninit<Snapshot>>,
) {
    if let (Some(p), Some(out)) = (p, out) {
        out.write(*p.latest());
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_record_event_from_frame(
    frame: Option<&RawFrame>,
    result: i32,
    sample: Option<&Snapshot>,
    event: Option<&mut MaybeUninit<Event>>,
) -> bool {
    let (Some(frame), Some(event)) = (frame, event) else {
        return false;
    };
    if let Some(value) = record(frame, result, sample) {
        event.write(value);
        return true;
    }
    false
}

#[cfg(feature = "sensor-host")]
#[unsafe(no_mangle)]
extern "C" fn coffee_submit_scale_quality(
    reason: u8,
    received_us: u64,
    generation: u32,
    scale_sequence: u32,
    address_type: u8,
    address: Option<&[u8; 6]>,
    request_id: u32,
    detail_status: i32,
) -> bool {
    crate::inbox::submit::scale(&Event {
        kind: SCALE_QUALITY,
        reason,
        quality_flags: quality::flags(reason),
        received_us,
        generation,
        scale_sequence,
        address_type,
        address: address.copied().unwrap_or_default(),
        count: 1,
        request_id,
        detail_status,
        ..Event::EMPTY
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_live_init(live: Option<&mut MaybeUninit<Live>>) {
    if let Some(live) = live {
        live.write(Live::EMPTY);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_live_connect(live: Option<&mut MaybeUninit<Live>>, generation: u32) {
    if let Some(live) = live {
        live.write(Live::connected(generation));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_live_invalidate(live: Option<&mut Live>) {
    if let Some(live) = live {
        live.invalidate();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_live_disconnect(live: Option<&mut Live>) {
    if let Some(live) = live {
        live.disconnect();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_live_publish(
    live: Option<&mut Live>,
    ready: bool,
    sample: Option<&Snapshot>,
) -> bool {
    let (Some(live), Some(sample)) = (live, sample) else {
        return false;
    };
    live.accept(ready, sample)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_live_snapshot(
    live: Option<&Live>,
    ready: bool,
    out: Option<&mut MaybeUninit<Snapshot>>,
) {
    if let (Some(live), Some(out)) = (live, out) {
        out.write(live.snapshot(ready));
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_scale_parse_advertisement(
    data: *const u8,
    len: usize,
    name: *mut u8,
    capacity: usize,
    has_service: Option<&mut MaybeUninit<bool>>,
) -> bool {
    let Some(found) = has_service else {
        return false;
    };
    if name.is_null() || capacity == 0 || (data.is_null() && len != 0) {
        return false;
    }
    let data = if len == 0 {
        &[][..]
    } else {
        unsafe { core::slice::from_raw_parts(data, len) }
    };
    let name = unsafe { core::slice::from_raw_parts_mut(name.cast::<MaybeUninit<u8>>(), capacity) };
    let (valid, service, bytes) = advertisement(data);
    found.write(service);
    for (out, byte) in name.iter_mut().zip(advertised_name(bytes, capacity)) {
        out.write(byte);
    }
    valid
}
