//! A record always advances the cutoff and reaches live telemetry. The
//! optional raw log owns a separate history retained across VM restarts.
#![forbid(unsafe_code)]
use super::{CAPACITY, Record, history_adapter as port};

/// Fill the worker's single, zeroed record. A modified frame records both
/// directions of the transformation. An injection has no received bytes.
fn from_control(record: &mut Record, event: &crate::control::Event) -> bool {
    let (length, bytes) = if event.injection {
        (event.output_length, &event.output)
    } else {
        (event.length, &event.original)
    };
    let Some(original) = bytes.get(..length as usize) else {
        return false;
    };
    let Some(output) = event.output.get(..event.output_length as usize) else {
        return false;
    };
    let Some(owners) = event
        .service_owner_ids
        .get(..event.service_owner_count as usize)
    else {
        return false;
    };
    record.direction = event.direction;
    record.origin = if event.injection { 1 } else { 2 };
    record.record_type = if event.injection { 2 } else { 1 };
    record.length = length.into();
    record.rx_read_us = if event.injection { 0 } else { event.rx_us };
    record.frame_ready_us = event.frame_ready_us;
    record.rule_processed_us = event.rule_processed_us;
    record.tx_lock_wait_us = event.tx_lock_wait_us;
    record.timing_flags = event.timing_flags;
    record.control_action = event.action;
    record.output_length = event.output_length;
    record.frame_id = event.frame_id;
    record.control_generation = event.generation;
    record.control_rule_id = event.rule_id;
    record.control_request_id = event.request_id;
    record.control_owner_count = event.service_owner_count;
    record.control_session_id = event.session_id;
    for (dst, src) in record.bytes.iter_mut().zip(original) {
        *dst = *src;
    }
    for (dst, src) in record.output_bytes.iter_mut().zip(output) {
        *dst = *src;
    }
    for (dst, src) in record.control_owner_ids.iter_mut().zip(owners) {
        *dst = *src;
    }
    true
}

#[repr(C)]
pub(super) struct Ring {
    records: [Record; CAPACITY as usize],
    head: u8,
    tail: u8,
    count: u8,
    dropped: u32,
}
const _: () = assert!(size_of::<Ring>() == 9736);

pub(super) struct History {
    ring: Option<&'static mut Ring>,
    high: u8,
    sequence: u32,
    enabled: bool,
    load_error: Option<i32>,
}

impl History {
    pub(super) const EMPTY: Self = Self {
        ring: None,
        high: 0,
        sequence: 0,
        enabled: false,
        load_error: None,
    };

    fn admit(&mut self, record: &mut Record) {
        self.sequence = self.sequence.wrapping_add(1);
        record.sequence = self.sequence;
        if !self.enabled {
            return;
        }
        let Some(ring) = self.ring.as_deref_mut() else {
            return;
        };
        if ring.count >= CAPACITY {
            ring.dropped = ring.dropped.saturating_add(1);
            return;
        }
        ring.records[(ring.tail % CAPACITY) as usize] = *record;
        ring.tail = ring.tail.wrapping_add(1) % CAPACITY;
        ring.count += 1;
        self.high = self.high.max(ring.count);
    }

    fn set(&mut self, enabled: bool, error: i32) {
        self.enabled = enabled;
        self.load_error = Some(error);
        if enabled {
            return;
        }
        if let Some(ring) = self.ring.as_deref_mut() {
            // The writer may finish a record that it already holds.
            ring.head = 0;
            ring.tail = 0;
            ring.count = 0;
        }
    }
}

use crate::capture_preference_adapter::{NO_MEM, Preference};
const SETTING: Preference = Preference::new(c"coffee_capture");

fn reserve() -> bool {
    if port::locked(|s| s.ring.is_some()) {
        return true;
    }
    let Some(block) = port::allocate() else {
        return false;
    };
    // A competing setup can publish first. Only the unused allocation
    // may be returned to PSRAM, and only after dropping the lock.
    let mut candidate = Some(block);
    port::locked(|s| {
        if s.ring.is_none() {
            s.ring = candidate.take().map(port::Block::install);
        }
    });
    true
}

#[inline(never)]
pub(in crate::transport) fn restore() {
    if port::locked(|s| s.load_error.is_some()) {
        return;
    }
    let (enabled, error) = match SETTING.read() {
        Ok(true) if !reserve() => (false, NO_MEM),
        Ok(enabled) => (enabled, 0),
        Err(error) => (false, error),
    };
    port::locked(|s| {
        if s.load_error.is_none() {
            s.set(enabled, error);
        }
    });
}

pub(super) enum Error {
    Allocation,
    Persistence(i32),
}

pub(super) fn configure(enabled: bool) -> Result<(), Error> {
    if enabled && !reserve() {
        return Err(Error::Allocation);
    }
    // Management requests are serialized by the one workspace client.
    // Forwarding keeps the previous setting through a failed commit.
    SETTING.write(enabled).map_err(Error::Persistence)?;
    port::locked(|s| s.set(enabled, 0));
    Ok(())
}

pub(super) fn settings() -> (bool, i32) {
    port::locked(|s| (s.enabled, s.load_error.unwrap_or(0)))
}

pub(crate) fn cutoff() -> u32 {
    port::locked(|s| s.sequence)
}

#[inline(never)]
pub(crate) fn snapshot() -> (u32, u32, u32) {
    port::locked(|s| match s.ring.as_deref() {
        Some(ring) => (ring.count.into(), s.high.into(), ring.dropped),
        None => (0, 0, 0),
    })
}

#[cfg(any(target_arch = "xtensa", feature = "logs-host"))]
#[inline(never)]
pub(crate) fn pop(out: &mut core::mem::MaybeUninit<Record>) -> bool {
    port::locked(|s| {
        let Some(ring) = s.ring.as_deref_mut() else {
            return false;
        };
        if ring.count == 0 {
            return false;
        }
        out.write(ring.records[(ring.head % CAPACITY) as usize]);
        ring.head = ring.head.wrapping_add(1) % CAPACITY;
        ring.count -= 1;
        true
    })
}

#[inline(never)]
fn publish(record: &mut Record) {
    port::locked(|s| s.admit(record));
    crate::inbox::capture(record);
}

// The directional worker retains its source until publication returns.
// Both paths include queue admission and the optional diagnostic ring.
#[inline(never)]
pub(in crate::transport) fn raw(
    direction: u8,
    tx: &crate::transport::worker_adapter::Metrics,
    bytes: &[u8],
) {
    if tx.count > bytes.len() || bytes.len() > port::EMPTY_RECORD.bytes.len() {
        return;
    }
    let mut record = port::EMPTY_RECORD;
    record.direction = direction;
    record.origin = tx.origin;
    record.flags = tx.flags;
    record.tx_fifo_enqueued = tx.count as u16;
    record.rx_read_us = tx.rx_us;
    record.tx_fifo_enqueued_us = tx.end_us;
    record.tx_lock_wait_us = tx.wait_us;
    record.length = bytes.len() as u16;
    record.timing_flags =
        u8::from(tx.rx_us != 0) | (u8::from(tx.measured) << 3) | (u8::from(tx.enqueued) << 4);
    for (dst, src) in record.bytes.iter_mut().zip(bytes) {
        *dst = *src;
    }
    publish(&mut record);
}

#[inline(never)]
pub(in crate::transport) fn control(
    event: &crate::control::Event,
    enqueued: usize,
    tx_us: u64,
    flags: u8,
) {
    if enqueued > usize::from(event.output_length) {
        return;
    }
    let mut record = port::EMPTY_RECORD;
    record.flags = flags;
    record.tx_fifo_enqueued = enqueued as u16;
    record.tx_fifo_enqueued_us = tx_us;
    if from_control(&mut record, event) {
        publish(&mut record);
    }
}
