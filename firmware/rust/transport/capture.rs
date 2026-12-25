//! Diagnostic capture drops new records on overflow. Machine events evict the
//! oldest entry instead, so a late reader sees the gap and current state.
mod adapter;
mod events;
#[cfg(any(target_arch = "xtensa", feature = "machine-events-host"))]
pub(crate) mod events_adapter;
#[cfg(any(target_arch = "xtensa", feature = "history-host"))]
pub(crate) mod history;
#[cfg(any(target_arch = "xtensa", feature = "history-host"))]
pub(super) mod history_adapter;
mod json;
pub(crate) mod recording;
pub(crate) mod subscription;

const CAPACITY: u8 = 32;
pub(crate) const BATCH: u8 = 16;

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Record {
    pub(crate) sequence: u32,
    pub(crate) direction: u8,
    pub(crate) origin: u8,
    pub(crate) flags: u8,
    pub(crate) length: u16,
    pub(crate) tx_fifo_enqueued: u16,
    pub(crate) rx_read_us: u64,
    pub(crate) tx_fifo_enqueued_us: u64,
    frame_ready_us: u64,
    rule_processed_us: u64,
    tx_lock_wait_us: u64,
    pub(crate) timing_flags: u8,
    pub(crate) bytes: [u8; 64],
    pub(crate) record_type: u8,
    control_action: u8,
    pub(crate) output_length: u8,
    pub(crate) output_bytes: [u8; 64],
    frame_id: u32,
    control_generation: u32,
    control_rule_id: u32,
    control_request_id: u32,
    control_session_id: [u8; 64],
    control_owner_count: u8,
    control_owner_ids: [u32; 8],
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Event {
    sequence: u32,
    frame_id: u32,
    kind: u8,
    direction: u8,
    action: u8,
    capture_flags: u8,
    length: u8,
    output_length: u8,
    tx_fifo_enqueued: u16,
    lost: u32,
    rx_us: u64,
    tx_fifo_enqueued_us: u64,
    frame_ready_us: u64,
    rule_processed_us: u64,
    tx_lock_wait_us: u64,
    timing_flags: u8,
    original: [u8; 64],
    output: [u8; 64],
    owner_count: u8,
    owner_ids: [u32; 8],
}

#[repr(C)]
pub struct Batch {
    count: u8,
    newest_sequence: u32,
    lost: u32,
    records: [Event; BATCH as usize],
}

#[repr(C)]
pub struct EventRing {
    records: [Event; CAPACITY as usize],
    head: u8,
    count: u8,
    sequence: u32,
    lost: u32,
}

const _: () = {
    assert!(size_of::<Event>() == 232);
    assert!(size_of::<Batch>() == 3728);
    assert!(size_of::<EventRing>() == 7440);
};
