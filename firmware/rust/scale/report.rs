//! Detached scale views. Control and display never read the diagnostic
//! history or allocate a workspace status object.
#![forbid(unsafe_code)]
use super::{
    Snapshot,
    lifecycle::{
        self, Owner,
        discovery::{Candidate, Peer},
    },
    start::{Heap, Memory},
};
use crate::snapshots::{RadioHandles, Scale, TareView};

impl Owner {
    pub(super) fn control_view(&self) -> Scale {
        let link = self.link_view();
        let sample = self.snapshot();
        let peer = self.search.selected();
        let selected = peer.is_some();
        let address = peer.unwrap_or_default();
        Scale {
            selected: selected.into(),
            connected: (link.connected && !link.disconnecting).into(),
            ready: link.ready.into(),
            sample_valid: sample.valid.into(),
            address_type: address.kind,
            address: address.bytes,
            sample_generation: sample.generation,
            connection_generation: link.generation,
            sample_sequence: sample.sequence,
            sample_received_us: sample.received_us,
        }
    }
}

#[cfg(any(feature = "ble-diagnostics", not(target_arch = "xtensa")))]
#[repr(C)]
pub(super) struct Diagnostics {
    pub(super) receive: super::diagnostics::Receive,
    pub(super) link: super::diagnostics::Status,
    readback: super::probe::ReadResult,
    probe: super::probe::Probe,
    mtu: u16,
    descriptor: u16,
}

#[repr(C)]
pub(super) struct Report {
    lifecycle: lifecycle::Snapshot,
    sample: Snapshot,
    pub(super) tare: TareView,
    pub(super) timer: super::timer::Status,
    ready_at: u64,
    stage_age: u64,
    startup_age: u64,
    sample_age: u64,
    pub(super) memory: Memory,
    pub(super) internal: Heap,
    pub(super) external: Heap,
    notices: lifecycle::notification::Counters,
    handles: RadioHandles,
    rows: [Candidate; 8],
    peer: Peer,
    count: u8,
    selected: bool,
    connected: bool,
    fresh: bool,
    phase: u8,
    generation: u32,
    scan: u32,
    events: u32,
    advertisements: u32,
    pub(super) timer_drops: u32,
    #[cfg(any(feature = "ble-diagnostics", not(target_arch = "xtensa")))]
    pub(super) diagnostics: Diagnostics,
}

impl Report {
    pub(super) fn read(&mut self, owner: &Owner) {
        self.lifecycle = owner.view;
        self.sample = owner.snapshot();
        self.notices = owner.notifications;
        let (phase, handles, ready) = owner.link.status();
        self.phase = phase as u8;
        self.handles = handles;
        self.ready_at = ready;
        let link = owner.link_view();
        self.generation = link.generation;
        self.connected = link.connected && !link.disconnecting;
        let peer = owner.search.selected();
        self.selected = peer.is_some();
        self.peer = peer.unwrap_or_default();
        self.scan = owner.search.generation();
        let rows = owner.search.rows();
        self.count = rows.len() as u8;
        for (out, row) in self.rows.iter_mut().zip(rows) {
            *out = *row;
        }
        self.events = owner.losses.callbacks;
        self.advertisements = owner.losses.advertisements;
        #[cfg(any(feature = "ble-diagnostics", not(target_arch = "xtensa")))]
        {
            self.diagnostics.readback = owner.readback.result;
            self.diagnostics.probe = owner.probe;
            self.diagnostics.mtu = owner.probe_mtu;
            self.diagnostics.descriptor = owner.probe_cccd;
        }
    }
    pub(super) fn age(&mut self, now: u64) {
        self.stage_age = now.saturating_sub(self.lifecycle.since) / 1000;
        self.startup_age = now.saturating_sub(self.lifecycle.startup) / 1000;
        self.sample_age = if self.sample.valid && now >= self.sample.received_us {
            (now - self.sample.received_us) / 1000
        } else {
            u64::MAX
        };
        self.fresh = self.sample_age <= 1000;
    }
}
