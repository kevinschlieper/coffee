//! The manager is the only consumer of both radio queues and the raw
//! notification ring. No mutex is held while decoding or recording.
#![forbid(unsafe_code)]
mod callback;
mod link;
use super::gatt::Gatt;
use super::lifecycle_adapter::manager as with_lifecycle;
use super::manager_adapter::Driver;
use super::{CAPACITY, Event, Processor, RawFrame, publication};
use crate::inbox_adapter::queue::ScaleBuffer;
use crate::recorder::constants::{
    SCALE_QUALITY, SCALE_REASON_CALLBACK_LOSS, SCALE_REASON_HANDOFF_LOSS,
};
use crate::snapshots::RadioTurn;
include!(concat!(env!("OUT_DIR"), "/radio_commands.rs"));

pub(super) const SETUP_TIMEOUT_US: u64 = 5_000_000;

impl crate::snapshots::RadioRequest {
    pub(super) fn discovery() -> Self {
        Self {
            kind: LINK_DISCOVERY,
            ..Self::EMPTY
        }
    }
    pub(super) fn tare(id: u32, automatic: bool) -> Self {
        Self {
            kind: LINK_TARE,
            id,
            automatic: automatic.into(),
            ..Self::EMPTY
        }
    }
    #[cfg(any(feature = "ble-diagnostics", not(target_arch = "xtensa")))]
    pub(super) fn probe(probe_kind: u8, id: u32) -> Self {
        Self {
            kind: LINK_PROBE,
            id,
            probe_kind,
            ..Self::EMPTY
        }
    }
}

// Use the queue's legacy advertisement limit for every source. Discovery
// validates the detached prefix when the manager takes this event.
pub(super) fn advertisement(
    generation: u32,
    address_type: u8,
    address: [u8; 6],
    rssi: i8,
    bytes: &[u8],
) {
    use crate::snapshots::RadioLink;
    let mut event = RadioLink {
        kind: LINK_ADVERTISEMENT,
        generation,
        address_type,
        address,
        rssi,
        ..RadioLink::EMPTY
    };
    for (out, byte) in event.advertisement.iter_mut().zip(bytes) {
        *out = *byte;
    }
    event.length = bytes.len().min(event.advertisement.len()) as u8;
    super::handoff_adapter::ingress::coffee_scale_queue_callback(&mut event);
}

#[derive(Clone, Copy)]
pub(super) enum Host {
    Synced,
    Reset(i32),
    Exited(i32),
}

// A reset callback must return to the SDK. If its event loop itself
// returns, publish the same loss of service and keep the external stack
// parked. Only a reboot can reclaim it. Never wait under either lock.
pub(super) fn host(signal: Host) {
    use super::handoff_adapter::ingress as port;
    let (kind, status) = match signal {
        Host::Synced => (LINK_SYNC, 0),
        Host::Reset(reason) | Host::Exited(reason) => (LINK_HOST_RESET, reason),
    };
    let mut event = crate::snapshots::RadioLink {
        kind,
        status,
        ..crate::snapshots::RadioLink::EMPTY
    };
    port::coffee_scale_queue_callback(&mut event);
    if matches!(signal, Host::Exited(_)) {
        while port::wait() {}
    }
}

// The callback can run before the queued connect or disconnect reaches
// the manager. Fence the live generation here, even if the queue is full.
pub(super) fn ingress(event: &mut crate::snapshots::RadioLink) -> bool {
    let handle = event.connection;
    let generation = event.generation;
    match (event.kind, event.subkind) {
        (RX_PEER, _) => {
            return with_lifecycle(|owner| {
                owner.record_mtu(
                    handle,
                    generation,
                    event.channel,
                    event.source,
                    event.mtu,
                    event.received_us,
                )
            });
        }
        (LINK_DISCONNECT, _) => {
            let mut fence = |owner: &mut super::lifecycle::Owner| {
                if owner.link.fence(handle, generation) {
                    owner.peer(&mut event.address_type, &mut event.address);
                }
            };
            #[cfg(any(feature = "ble-diagnostics", not(target_arch = "xtensa")))]
            super::client_adapter::trace(|owner, trace| {
                trace.disconnect(event.received_us, handle, generation, event.status as u16);
                fence(owner);
            });
            #[cfg(all(target_arch = "xtensa", not(feature = "ble-diagnostics")))]
            with_lifecycle(|owner| fence(owner));
        }
        #[cfg(any(feature = "ble-diagnostics", not(target_arch = "xtensa")))]
        (LINK_BEGIN, _) => {
            super::diagnostics_adapter::record(super::diagnostics::Event::new(
                event.received_us,
                handle,
                generation,
                super::diagnostics::CONNECT,
                event.status,
            ));
            if event.status == 0 {
                trace_connection(handle, generation, event.received_us, false);
            }
        }
        #[cfg(any(feature = "ble-diagnostics", not(target_arch = "xtensa")))]
        (PROBE_MTU_COMPLETE, _) | (RX_DESCRIPTOR, PROBE_DESC) | (RX_WRITE, PROBE_WRITE) => {
            event.generation =
                with_lifecycle(|owner| owner.probe.generation(event.request_id, handle));
        }
        _ => {}
    }
    true
}

#[cfg(any(feature = "ble-diagnostics", not(target_arch = "xtensa")))]
pub(super) fn trace_connection(handle: u16, generation: u32, at: u64, birth: bool) {
    super::client_adapter::trace(|owner, trace| {
        if handle != u16::MAX && owner.current(generation) {
            trace.connect(handle, generation, at, birth);
        }
    });
}

pub(super) fn missed(event: &crate::snapshots::RadioLink) {
    with_lifecycle(|owner| {
        owner
            .losses
            .missed(event.kind == LINK_ADVERTISEMENT, event.received_us)
    });
}

pub(super) type Batch = [RawFrame; CAPACITY];
struct Manager<'a> {
    driver: &'a Driver,
    turn: &'a mut RadioTurn,
    outbox: &'a mut ScaleBuffer,
    processor: &'a mut Processor,
    gatt: &'a mut Gatt,
    dropped: u32,
    lost: u32,
}

fn wait_ms(now: u64, wake: u64) -> u32 {
    if wake == u64::MAX {
        return u32::MAX;
    }
    wake.saturating_sub(now).div_ceil(1000).min(u32::MAX as u64) as u32
}

impl Manager<'_> {
    fn io(&mut self, op: u8) -> i32 {
        #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
        {
            use super::start_adapter::queues;
            match op {
                REQUEST | DEQUEUE => {
                    return queues::request(op == REQUEST, &mut self.turn.request).into();
                }
                CALLBACK => return queues::event(&mut self.turn.link).into(),
                REARM | REARM_CALLBACKS => return queues::depth(op == REARM),
                _ => {}
            }
        }
        self.driver.service(op, self.turn)
    }

    fn startup(&mut self, op: u8) -> i32 {
        self.driver.startup(op, self.turn)
    }

    fn start(&mut self) -> bool {
        self.startup(BEGIN);
        let now = self.turn.now_us;
        if !with_lifecycle(|owner| owner.begin(now)) {
            return false;
        }
        let status = super::start::controller(self.turn.config.no_memory, || self.startup(INIT));
        if !self.start_result(false, status) {
            return false;
        }
        // An independent timer may have expired between the successful
        // result and creation of the NimBLE host task.
        self.startup(FENCE);
        let now = self.turn.now_us;
        let timeout = self.turn.config.timeout;
        if !with_lifecycle(|owner| !owner.expire(now, timeout) && owner.host_allowed()) {
            return false;
        }
        let status = self.startup(HOST_START);
        self.start_result(true, status)
    }

    fn start_result(&mut self, host: bool, status: i32) -> bool {
        self.startup(FENCE);
        let now = self.turn.now_us;
        let timeout = self.turn.config.timeout;
        with_lifecycle(|owner| !owner.expire(now, timeout) && owner.result(host, status, now))
    }

    #[inline(never)]
    fn timer(&mut self, write: bool) {
        self.io(CLOCK);
        let command = super::lifecycle_adapter::timer_turn(self.turn, write);
        if command == 0 {
            return;
        }
        let status = self.io(TIMER_WRITE);
        if status != 0 {
            self.io(CLOCK);
            super::lifecycle_adapter::write_error(
                self.turn.link.generation,
                command,
                status,
                self.turn.now_us,
            );
        }
    }

    fn drain(&mut self, operation: u8, limit: u8) {
        // A producer can refill a queue while it is drained. Give every
        // source one queue capacity per wake, then re-arm if still busy.
        for _ in 0..limit {
            self.turn.dial = 0;
            self.turn.link.kind = 0;
            self.turn.sequence = self.processor.latest().sequence;
            if self.io(operation) == 0 {
                break;
            }
            if operation == CALLBACK {
                self.callback();
            } else if !self.request() {
                break;
            }
            self.link();
            if self.turn.dial != 0 {
                self.dial();
            }
        }
    }

    fn record(&mut self, event: &Event) {
        crate::inbox::submit::scale_from(self.outbox, event);
    }

    fn report_loss(&mut self, reason: u8, first: u64, last: u64, count: u32) {
        if count == 0 {
            return;
        }
        self.record(&Event {
            kind: SCALE_QUALITY,
            reason,
            quality_flags: super::quality::flags(reason),
            received_us: first,
            loss_first_us: first,
            loss_last_us: last,
            generation: self.turn.generation,
            scale_sequence: self.processor.latest().sequence,
            address_type: self.turn.address_type,
            address: self.turn.address,
            count,
            ..Event::EMPTY
        });
    }

    // Keep sample and publication scratch off the stack during callback
    // dispatch. Both use a detached event but never at the same time.
    #[inline(never)]
    fn take_samples(&mut self, batch: &mut Batch) {
        let (count, total, first, last) = super::handoff_adapter::detach(batch);
        // Release the pipeline lock before taking the lifecycle lock. Snapshot
        // the callback interval and peer together, then record both losses.
        let dropped = self.dropped;
        let (begin, end) = with_lifecycle(|owner| {
            let (mut begin, mut end) = (0, 0);
            owner.losses.detach(&mut self.dropped, &mut begin, &mut end);
            self.turn.generation = owner.link_view().generation;
            owner.peer(&mut self.turn.address_type, &mut self.turn.address);
            (begin, end)
        });
        self.report_loss(
            SCALE_REASON_HANDOFF_LOSS,
            first,
            last,
            total.wrapping_sub(self.lost),
        );
        self.lost = total;
        self.report_loss(
            SCALE_REASON_CALLBACK_LOSS,
            begin,
            end,
            self.dropped.wrapping_sub(dropped),
        );
        for frame in batch.iter().take(count) {
            if let Some(event) = self.processor.consume(frame, self.lost) {
                self.record(&event);
            }
        }
        let published = publication::publish(self.processor.finish_batch(self.lost));
        if let Some(event) = publication::observe_tare(&published, self.turn.now_us) {
            self.record(&event);
        }
    }

    fn run(&mut self, batch: &mut Batch) {
        if !self.start() {
            with_lifecycle(|owner| owner.probe_clear(true));
            while self.startup(PARK) > 0 {}
            return;
        }
        loop {
            self.io(CLOCK);
            let deadline = super::lifecycle_adapter::deadline().min(self.gatt.deadline());
            self.turn.wait_ms = wait_ms(self.turn.now_us, deadline);
            let wake = self.io(WAIT);
            if wake < 0 {
                break;
            }
            let error = self.turn.config.no_memory;
            if super::lifecycle_adapter::overrun(error) {
                self.lose_tare(error);
                with_lifecycle(|owner| owner.fail(super::lifecycle::NOTIFY_STAGE, error));
                continue;
            }
            self.timer(true);
            self.drain(REQUEST, REQUESTS);
            self.timer(false);
            self.drain(CALLBACK, CALLBACKS);
            self.timer(false);
            self.expire();
            self.take_samples(batch);
            self.timer(true);
            let check = if super::lifecycle_adapter::write_pending() {
                REARM_CALLBACKS
            } else {
                REARM
            };
            if self.io(check) > 0 {
                super::start_adapter::signal();
            }
        }
    }
}

#[inline(always)]
pub(super) fn run(
    driver: &Driver,
    turn: &mut RadioTurn,
    batch: &mut Batch,
    gatt: &mut Gatt,
    outbox: &mut ScaleBuffer,
    processor: &mut Processor,
) {
    let mut manager = Manager {
        driver,
        turn,
        outbox,
        processor,
        gatt,
        dropped: 0,
        lost: 0,
    };
    manager.run(batch);
}

#[cfg(not(target_arch = "xtensa"))]
pub(super) fn host_tare(driver: &Driver, turn: &mut RadioTurn, loss: i32) {
    let mut processor = Processor::default();
    let mut manager = Manager {
        driver,
        turn,
        outbox: &mut ScaleBuffer::new(),
        processor: &mut processor,
        gatt: &mut Gatt::default(),
        dropped: 0,
        lost: 0,
    };
    if loss == 0 {
        manager.submit_tare();
    } else {
        manager.lose_tare(loss);
    }
}
