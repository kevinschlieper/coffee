//! Only complete sample intervals and matching terminal receipts
//! establish the minimum durable shot duration.
#![forbid(unsafe_code)]
use crate::{recorder::constants::*, snapshots::ShotEvent};
include!(concat!(env!("OUT_DIR"), "/storage_commands.rs"));

impl ShotEvent {
    pub(crate) fn observed_duration(&self) -> bool {
        if self
            .event_at_us
            .saturating_sub(self.start.start_monotonic_us)
            < MINIMUM_DURATION_US
        {
            return false;
        }
        match self.kind() {
            EVENT_SAMPLE => {
                self.cycle_count == 5
                    && self.interval_end_us == self.event_at_us
                    && self.interval_start_us <= self.interval_end_us
                    && self.quality_flags & QUALITY_SEQUENCE_GAP == 0
            }
            EVENT_TERMINAL => {
                self.expected_sequence == self.sequence
                    && matches!(self.terminal_status, COMPLETE | INCOMPLETE)
            }
            _ => false,
        }
    }
}
