//! The VM codec uses the descriptor, checksum and signal decoder of the
//! control and subscription owners. Public IDs need not be in wire order.
#![forbid(unsafe_code)]
use super::{
    Descriptor, GICAR, Signal,
    protocol::{FRAME_INDEX, FRAMES, SIGNALS},
};

pub(super) const COUNT: usize = SIGNALS.len();
const _: () = assert!(COUNT <= u32::BITS as usize);

pub(super) fn frame(id: u32) -> Option<&'static Descriptor> {
    Some(&FRAMES.get(*FRAME_INDEX.get(id as usize)?)?.0)
}

pub(super) fn signal(id: u32) -> Option<&'static Signal> {
    SIGNALS.iter().find(|signal| signal.id == id as usize)
}

pub(super) fn make(desc: &Descriptor, input: &[u8], output: &mut [u8]) -> bool {
    if input.len().checked_add(2) != Some(output.len()) {
        return false;
    }
    let mut payload = input.iter();
    for (i, dst) in output.iter_mut().enumerate() {
        if i == 0 {
            *dst = desc.header;
        } else if i != usize::from(desc.checksum_offset) {
            let Some(&next) = payload.next() else {
                return false;
            };
            *dst = next;
        }
    }
    desc.repair(output);
    desc.accepts(output)
}

pub(super) fn decode(id: u32, bytes: &[u8], values: &mut [i32; COUNT]) -> Option<(u32, i32)> {
    let dir = *FRAME_INDEX.get(id as usize)?;
    if !FRAMES.get(dir)?.0.accepts(bytes) {
        return None;
    }
    let mut mask = 0;
    for signal in &SIGNALS {
        if usize::from(signal.direction) == dir {
            *values.get_mut(signal.id)? = signal.decode(bytes)?;
            mask |= 1u32.checked_shl(signal.id as u32)?;
        }
    }
    Some((mask, if dir == GICAR { sensor_adc(bytes) } else { -1 }))
}

impl Signal {
    pub(super) fn read(&self, bytes: &[u8]) -> Option<i32> {
        if !FRAMES.get(usize::from(self.direction))?.0.accepts(bytes) {
            return None;
        }
        self.decode(bytes)
    }

    pub(super) fn encode(&self, value: i32) -> Option<(u8, u8, u8)> {
        if !(self.min..=self.max).contains(&value) {
            return None;
        }
        let bits = if self.boolean {
            match value {
                0 => 0,
                1 => self.mask,
                _ => return None,
            }
        } else {
            ((value as u8) << self.shift) & self.mask
        };
        Some((self.offset as u8, self.mask, bits))
    }
}

pub(crate) fn sensor_adc(bytes: &[u8]) -> i32 {
    let Some(&[high, low, carry]) = bytes.get(8..11) else {
        return -1;
    };
    if high > 127 || low > 127 || !matches!(carry, 0 | 127) {
        return -1;
    }
    let raw = (i32::from(high) << 8) + i32::from(low) + if carry == 127 { 128 } else { 0 };
    if (2..1019).contains(&raw) { raw } else { -1 }
}
