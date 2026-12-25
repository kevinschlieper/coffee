//! UART frame provenance and independent, loss-aware event cursors.
#![forbid(unsafe_code)]

use super::{BATCH, Batch, CAPACITY, Event, EventRing};

impl EventRing {
    pub(super) fn push(&mut self, event: Option<&Event>) -> bool {
        let Some(event) = event.filter(|_| self.sequence != u32::MAX) else {
            self.lost = self.lost.saturating_add(1);
            return false;
        };
        let slot = self.head.wrapping_add(self.count) % CAPACITY;
        if self.count >= CAPACITY {
            self.head = self.head.wrapping_add(1) % CAPACITY;
            self.lost = self.lost.saturating_add(1);
        } else {
            self.count += 1;
        }
        self.sequence += 1;
        let out = &mut self.records[slot as usize];
        *out = *event;
        out.sequence = self.sequence;
        if out.frame_id == 0 && out.kind == 0 {
            out.frame_id = self.sequence;
        }
        true
    }

    /// The caller clears the detached batch before acquiring the lock.
    pub(super) fn read(&self, after: u32, limit: u8, out: &mut Batch) {
        out.newest_sequence = self.sequence;
        if self.count == 0 {
            return;
        }
        let oldest = self.records[(self.head % CAPACITY) as usize].sequence;
        out.lost = oldest.saturating_sub(after).saturating_sub(1);
        for i in 0..self.count.min(CAPACITY) {
            if out.count >= limit {
                break;
            }
            let slot = self.head.wrapping_add(i) % CAPACITY;
            let event = &self.records[slot as usize];
            if event.sequence > after {
                out.records[(out.count % BATCH) as usize] = *event;
                out.count += 1;
            }
        }
    }
}

#[cfg(any(target_arch = "xtensa", feature = "machine-events-host"))]
mod publication {
    use super::Event;
    use crate::{ingress::Channel, snapshots::RxFrame, transport::capture::Record};

    const RX: u8 = 1;
    const FRAME_READY: u8 = 2;

    impl Event {
        const EMPTY: Self = Self {
            sequence: 0,
            frame_id: 0,
            kind: 0,
            direction: 0,
            action: 0,
            capture_flags: 0,
            length: 0,
            output_length: 0,
            tx_fifo_enqueued: 0,
            lost: 0,
            rx_us: 0,
            tx_fifo_enqueued_us: 0,
            frame_ready_us: 0,
            rule_processed_us: 0,
            tx_lock_wait_us: 0,
            timing_flags: 0,
            original: [0; 64],
            output: [0; 64],
            owner_count: 0,
            owner_ids: [0; 8],
        };

        pub(in crate::transport::capture) fn gap(lost: u32, at: u64) -> Self {
            Self {
                kind: 1,
                direction: u8::MAX,
                lost,
                rx_us: at,
                ..Self::EMPTY
            }
        }

        pub(in crate::transport::capture) fn frame(
            frame: &RxFrame,
            channel: Channel,
            record: &Record,
        ) -> Option<Self> {
            if frame.ready == 0 {
                return None;
            }
            let length = match channel {
                Channel::Lcc => crate::control::COMMAND_BYTES,
                Channel::Gicar => frame.bytes.len(),
            };
            let mut out = Self {
                direction: record.direction,
                frame_id: record.frame_id,
                capture_flags: record.flags,
                length: length as u8,
                ..Self::EMPTY
            };
            for (dst, src) in out.original.iter_mut().zip(frame.bytes.iter().take(length)) {
                *dst = *src;
            }
            if record.record_type == 1 {
                out.action = record.control_action;
                out.rx_us = record.rx_read_us;
                out.tx_fifo_enqueued_us = record.tx_fifo_enqueued_us;
                out.frame_ready_us = record.frame_ready_us;
                out.rule_processed_us = record.rule_processed_us;
                out.tx_lock_wait_us = record.tx_lock_wait_us;
                out.tx_fifo_enqueued = record.tx_fifo_enqueued;
                out.timing_flags = record.timing_flags;
            } else {
                // Raw TX receipts identify chunks. Only the first and last
                // receive timestamps can be attributed to an assembled frame.
                out.rx_us = frame.first_us;
                out.frame_ready_us = record.rx_read_us;
                out.timing_flags =
                    u8::from(out.rx_us != 0) * RX | u8::from(out.frame_ready_us != 0) * FRAME_READY;
            }
            if record.record_type == 1 && usize::from(record.length) == length {
                out.output_length = record.output_length.min(out.output.len() as u8);
                for (dst, src) in out
                    .output
                    .iter_mut()
                    .zip(record.output_bytes.iter())
                    .take(usize::from(out.output_length))
                {
                    *dst = *src;
                }
                out.owner_count = record.control_owner_count.min(out.owner_ids.len() as u8);
                for (dst, src) in out
                    .owner_ids
                    .iter_mut()
                    .zip(record.control_owner_ids.iter())
                    .take(usize::from(out.owner_count))
                {
                    *dst = *src;
                }
            } else {
                out.output = out.original;
                out.output_length = out.length;
            }
            Some(out)
        }
    }
}
