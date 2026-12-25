//! Decode scale advertisements and frames, filter one generation at a
//! time and publish detached samples and quality events.
#![forbid(unsafe_code)]
use super::{gatt, quality};
pub(super) const FRAME_BYTES: usize = 20;
const VALID: i32 = 0;
pub(super) const INVALID: i32 = 1;
const STALE: i32 = 2;

#[derive(Default, Clone, Copy, PartialEq)]
#[repr(C)]
pub(super) struct Decoded {
    pub(super) weight_cg: i32,
    flow_cg_s: i32,
    scale_timer_ms: u32,
    display_unit_code: u8,
    battery_percent: u8,
    smoothing: u8,
    raw_byte_18: u8,
}

use crate::recorder::constants::{
    SCALE_QUALITY, SCALE_REASON_MALFORMED, SCALE_REASON_STALE_GENERATION, SCALE_SAMPLE,
};
pub(super) use crate::snapshots::RawFrame;

impl Default for RawFrame {
    fn default() -> Self {
        Self::EMPTY
    }
}

#[derive(Default, Clone, Copy, PartialEq)]
#[repr(C)]
pub(super) struct Snapshot {
    pub(super) valid: bool,
    pub(super) decoded: Decoded,
    filtered_weight_cg: i32,
    pub(super) received_us: u64,
    pub(super) generation: u32,
    pub(super) sequence: u32,
    invalid_frames: u32,
    stale_generation_frames: u32,
    lost_frames: u32,
}

pub(super) use crate::snapshots::ScaleEvent as Event;

impl Default for Event {
    fn default() -> Self {
        Self::EMPTY
    }
}

#[derive(Default, Clone, Copy)]
#[cfg_attr(not(target_arch = "xtensa"), repr(C))]
pub(super) struct Live {
    pub(super) connected: bool,
    pub(super) generation: u32,
    sample: Snapshot,
}

#[derive(Default)]
#[cfg_attr(not(target_arch = "xtensa"), repr(C))]
pub(super) struct Processor {
    generation: u32,
    invalid_frames: u32,
    stale_generation_frames: u32,
    latest: Snapshot,
    weight_history: [i32; 3],
    weight_history_count: u8,
    weight_history_next: u8,
}

pub(super) fn decode(b: &[u8; FRAME_BYTES]) -> Option<Decoded> {
    if b[0] != 3
        || b[1] != 0x0b
        || !matches!(b[5], 1 | 2)
        || b[13] > 100
        || b.iter().fold(0, |sum, x| sum ^ x) != 0
    {
        return None;
    }
    fn signed(sign: u8, magnitude: i32) -> Option<i32> {
        match sign {
            b'-' => Some(-magnitude),
            b'+' => Some(magnitude),
            _ => None,
        }
    }
    Some(Decoded {
        weight_cg: signed(b[6], i32::from_be_bytes([0, b[7], b[8], b[9]]))?,
        flow_cg_s: signed(b[10], i32::from_be_bytes([0, 0, b[11], b[12]]))?,
        scale_timer_ms: u32::from_be_bytes([0, b[2], b[3], b[4]]),
        display_unit_code: b[5],
        battery_percent: b[13],
        smoothing: b[17],
        raw_byte_18: b[18],
    })
}

impl Processor {
    pub(super) fn latest(&self) -> &Snapshot {
        &self.latest
    }

    #[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
    pub(super) fn consume(&mut self, frame: &RawFrame, lost: u32) -> Option<Event> {
        let result = self.process(frame, lost);
        record(frame, result, Some(self.latest()))
    }

    #[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
    pub(super) fn finish_batch(&mut self, lost: u32) -> &Snapshot {
        // Loss can advance even when the detached batch is empty.
        self.latest.lost_frames = lost;
        self.latest()
    }

    fn filter(&mut self, weight: i32) -> i32 {
        if self.weight_history_count == 0 {
            self.weight_history = [weight; 3];
            self.weight_history_count = 1;
            self.weight_history_next = 1;
        } else {
            let slot = self.weight_history_next % 3;
            self.weight_history[slot as usize] = weight;
            self.weight_history_next = (slot + 1) % 3;
            self.weight_history_count = self.weight_history_count.saturating_add(1).min(3);
        }
        let [a, b, c] = self.weight_history;
        crate::median3(a, b, c)
    }

    pub(super) fn process(&mut self, frame: &RawFrame, lost: u32) -> i32 {
        let result = if frame.generation != self.generation {
            self.stale_generation_frames = self.stale_generation_frames.wrapping_add(1);
            STALE
        } else if let Some(sample) =
            decode(&frame.bytes).filter(|_| frame.length as usize == FRAME_BYTES)
        {
            self.latest.valid = true;
            self.latest.decoded = sample;
            self.latest.filtered_weight_cg = self.filter(sample.weight_cg);
            self.latest.received_us = frame.received_us;
            self.latest.generation = frame.generation;
            self.latest.sequence = self.latest.sequence.wrapping_add(1);
            VALID
        } else {
            self.invalid_frames = self.invalid_frames.wrapping_add(1);
            INVALID
        };
        self.latest.invalid_frames = self.invalid_frames;
        self.latest.stale_generation_frames = self.stale_generation_frames;
        self.latest.lost_frames = lost;
        result
    }

    pub(super) fn new_generation(&mut self) -> u32 {
        self.generation = self.generation.wrapping_add(1).max(1);
        self.weight_history_count = 0;
        self.weight_history_next = 0;
        self.latest.valid = false;
        self.latest.generation = self.generation;
        self.latest.sequence = 0;
        self.generation
    }
}

pub(super) fn record(frame: &RawFrame, result: i32, sample: Option<&Snapshot>) -> Option<Event> {
    if frame.received_us == 0
        || (result == VALID
            && !sample.is_some_and(|s| {
                s.valid && s.received_us == frame.received_us && s.generation == frame.generation
            }))
    {
        return None;
    }
    let mut out = Event {
        received_us: frame.received_us,
        address_type: frame.address_type,
        address: frame.address,
        generation: frame.generation,
        scale_sequence: sample.map_or(0, |s| s.sequence),
        ..Event::default()
    };
    if let (VALID, Some(s)) = (result, sample) {
        out.kind = SCALE_SAMPLE;
        out.weight_cg = s.decoded.weight_cg;
        out.filtered_weight_cg = s.filtered_weight_cg;
        out.reported_flow_cg_s = s.decoded.flow_cg_s;
        out.scale_timer_ms = s.decoded.scale_timer_ms;
        out.display_unit_code = s.decoded.display_unit_code;
        out.battery_percent = s.decoded.battery_percent;
        out.smoothing = s.decoded.smoothing;
        out.raw_byte_18 = s.decoded.raw_byte_18;
    } else {
        out.kind = SCALE_QUALITY;
        out.count = 1;
        out.reason = match result {
            STALE => SCALE_REASON_STALE_GENERATION,
            INVALID => SCALE_REASON_MALFORMED,
            _ => return None,
        };
        out.quality_flags = quality::flags(out.reason);
    }
    Some(out)
}

impl Live {
    pub(super) const EMPTY: Self = Self {
        connected: false,
        generation: 0,
        sample: Snapshot {
            valid: false,
            decoded: Decoded {
                weight_cg: 0,
                flow_cg_s: 0,
                scale_timer_ms: 0,
                display_unit_code: 0,
                battery_percent: 0,
                smoothing: 0,
                raw_byte_18: 0,
            },
            filtered_weight_cg: 0,
            received_us: 0,
            generation: 0,
            sequence: 0,
            invalid_frames: 0,
            stale_generation_frames: 0,
            lost_frames: 0,
        },
    };

    pub(super) fn connected(generation: u32) -> Self {
        Self {
            connected: true,
            generation,
            sample: Snapshot {
                generation,
                ..Snapshot::default()
            },
        }
    }

    pub(super) fn invalidate(&mut self) {
        self.sample.valid = false;
    }

    pub(super) fn sequence(&self) -> u32 {
        self.sample.sequence
    }

    pub(super) fn disconnect(&mut self) {
        self.connected = false;
        self.invalidate();
    }

    pub(super) fn accept(&mut self, ready: bool, sample: &Snapshot) -> bool {
        if !ready || !self.connected || self.generation != sample.generation {
            return false;
        }
        self.sample = *sample;
        true
    }

    pub(super) fn snapshot(&self, ready: bool) -> Snapshot {
        let mut sample = self.sample;
        sample.valid &= self.connected && ready && sample.generation == self.generation;
        sample
    }
}

pub(super) fn advertised_name(bytes: &[u8], capacity: usize) -> impl Iterator<Item = u8> + '_ {
    bytes
        .iter()
        .take(capacity.saturating_sub(1))
        .map(|&b| if (0x20..=0x7e).contains(&b) { b } else { b'?' })
        .chain(core::iter::once(0))
}

// The host ABI exposes fields preceding a malformed suffix. Discovery requires a complete report.
pub(super) fn advertisement(mut fields: &[u8]) -> (bool, bool, &[u8]) {
    let mut service = false;
    let mut name = &[][..];
    while let Some((&n, rest)) = fields.split_first() {
        if n == 0 {
            break;
        }
        let Some((field, next)) = rest.split_at_checked(n as usize) else {
            return (false, service, name);
        };
        let Some((&kind, value)) = field.split_first() else {
            return (false, service, name);
        };
        match kind {
            2 | 3 if value.len() % 2 == 0 => {
                service |= value
                    .chunks_exact(2)
                    .any(|uuid| uuid == gatt::SERVICE_UUID.to_le_bytes());
            }
            8 | 9 if name.is_empty() => name = value,
            _ => {}
        }
        fields = next;
    }
    (true, service, name)
}
