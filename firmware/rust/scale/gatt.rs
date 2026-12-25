//! The BLE manager owns this state. NimBLE operations enqueue results
//! for later processing and must not re-enter the manager synchronously.
#![forbid(unsafe_code)]
use super::gatt_adapter::Ops;

pub(super) const SERVICE_UUID: u16 = 0x0ffe;
const NOTIFY_UUID: u16 = 0xff11;
const COMMAND_UUID: u16 = 0xff12;
const CCCD_UUID: u16 = 0x2902;
const NOTIFICATIONS: [u8; 2] = 1u16.to_le_bytes();

#[cfg_attr(not(target_arch = "xtensa"), repr(C))]
#[derive(Clone, Copy)]
pub struct Evidence {
    valid: bool,
    conn: u16,
    cid: u16,
    mtu: u16,
    generation: u32,
    observed: u64,
}

#[cfg_attr(not(target_arch = "xtensa"), repr(C))]
#[derive(Default)]
struct Handles {
    service_start: u16,
    service_end: u16,
    notify_def: u16,
    notify: u16,
    notify_end: u16,
    command_def: u16,
    command: u16,
    command_end: u16,
    command_cccd: u16,
    command_notify: bool,
    probe_phase: u32,
    probe_id: u32,
}

#[cfg_attr(not(target_arch = "xtensa"), repr(C))]
#[derive(Default)]
pub struct Gatt {
    phase: u32,
    setup: u32,
    conn: u16,
    generation: u32,
    deadline: u64,
    mtu: u16,
    error: i32,
    handles: Handles,
    cccd: u16,
}

const SERVICE: u32 = 1;
const CHARACTERISTICS: u32 = 2;
const DESCRIPTORS: u32 = 3;
const SUBSCRIBING: u32 = 4;
const READY: u32 = 5;
const FAILED: u32 = 6;

const MTU_PENDING: u32 = 1;
const PEER_PENDING: u32 = 2;
const STARTED: u32 = 4;
const SETUP_FAILED: u32 = 5;

pub(super) const STALE: u32 = 0;
const DISCOVERING: u32 = 1;
pub(super) const ERROR: u32 = 2;

#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
use crate::snapshots::RadioHandles;

#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
impl Ops {
    // Commit each phase before handing the request to NimBLE. No lock
    // spans a clock read or a driver call, even on immediate failure.
    fn enter(&self, stage: u32) -> bool {
        use super::lifecycle::{SUBSCRIBE, SUBSCRIBING};
        #[cfg(target_arch = "xtensa")]
        let now = super::manager_adapter::clock_us();
        #[cfg(not(target_arch = "xtensa"))]
        let now = match self.clock_us {
            Some(clock) => clock(),
            None => return true,
        };
        super::lifecycle_adapter::manager(|owner| {
            if stage == SUBSCRIBE {
                owner.transition(SUBSCRIBING, stage, now)
            } else {
                owner.discovery(stage, now);
                true
            }
        })
    }
}

impl Evidence {
    pub(super) const EMPTY: Self = Self {
        valid: false,
        conn: 0,
        cid: 0,
        mtu: 0,
        generation: 0,
        observed: 0,
    };

    pub(super) fn matches(&self, conn: u16, generation: u32, att: u16, minimum: u16) -> bool {
        self.valid
            && generation != 0
            && self.conn == conn
            && self.generation == generation
            && self.cid == att
            && self.mtu >= minimum
    }

    pub(super) fn peer(&self, handle: u16, generation: u32, att: u16) -> (u16, u64) {
        if self.matches(handle, generation, att, 23) {
            (self.mtu, self.observed)
        } else {
            (0, 0)
        }
    }

    pub(super) fn record(
        &mut self,
        conn: u16,
        generation: u32,
        cid: u16,
        mtu: u16,
        observed: u64,
    ) -> bool {
        if generation == 0 {
            return false;
        }
        if self.valid {
            return self.conn == conn
                && self.generation == generation
                && self.cid == cid
                && self.mtu == mtu;
        }
        *self = Self::att(conn, generation, cid, mtu, observed);
        true
    }

    pub(super) fn att(conn: u16, generation: u32, cid: u16, mtu: u16, observed: u64) -> Self {
        Self {
            valid: true,
            conn,
            generation,
            cid,
            mtu,
            observed,
        }
    }
}

#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
impl Gatt {
    pub(super) fn publish(&self, out: &mut RadioHandles) {
        let h = &self.handles;
        *out = RadioHandles {
            service_start: h.service_start,
            service_end: h.service_end,
            notify: h.notify,
            notify_definition: h.notify_def,
            notify_end: h.notify_end,
            command: h.command,
            cccd: self.cccd,
            command_cccd: h.command_cccd,
            mtu: self.mtu,
        };
    }

    pub(super) fn error(&self) -> i32 {
        self.error
    }

    pub(super) fn deadline(&self) -> u64 {
        if matches!(self.setup, MTU_PENDING | PEER_PENDING) && self.deadline != 0 {
            self.deadline
        } else {
            u64::MAX
        }
    }
}

pub(super) fn notification_route(
    ready: bool,
    connection: u16,
    notify: u16,
    incoming: u16,
    attribute: u16,
    has_mbuf: bool,
) -> u32 {
    if !ready {
        1
    } else if connection != incoming {
        2
    } else if notify != attribute {
        3
    } else if !has_mbuf {
        4
    } else {
        0
    }
}

impl Gatt {
    #[cfg(not(target_arch = "xtensa"))]
    pub(super) fn route(&self, conn: u16, attribute: u16, has_mbuf: bool) -> u32 {
        notification_route(
            self.phase == READY,
            self.conn,
            self.handles.notify,
            conn,
            attribute,
            has_mbuf,
        )
    }

    fn fail(&mut self, code: i32) -> i32 {
        self.phase = FAILED;
        if code == 0 { -1 } else { code }
    }
    fn submitted(&mut self, code: i32) -> i32 {
        if code == 0 { 0 } else { self.fail(code) }
    }
    fn setup_failed(&mut self, code: i32) -> u32 {
        self.error = self.fail(code);
        self.setup = SETUP_FAILED;
        self.deadline = 0;
        ERROR
    }
    fn prepare(&mut self, conn: u16, generation: u32, now: u64, timeout: u64) -> bool {
        if generation == 0 || timeout == 0 || self.setup != 0 {
            return false;
        }
        self.conn = conn;
        self.generation = generation;
        self.setup = MTU_PENDING;
        self.deadline = now.saturating_add(timeout);
        self.mtu = 0;
        self.error = 0;
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_mtu(
        &mut self,
        expected: u32,
        conn: u16,
        generation: u32,
        at: u64,
        status: i32,
        mtu: u16,
        minimum: u16,
        invalid: i32,
        timeout: i32,
        ops: Option<&Ops>,
    ) -> u32 {
        if self.setup != expected || self.conn != conn || self.generation != generation {
            return STALE;
        }
        if at >= self.deadline {
            return self.setup_failed(timeout);
        }
        if status != 0 {
            return self.setup_failed(status);
        }
        if mtu < minimum {
            return self.setup_failed(invalid);
        }
        self.mtu = mtu;
        self.error = 0;
        self.deadline = 0;
        let Some(driver) = ops else {
            return self.setup_failed(-1);
        };
        self.setup = STARTED;
        self.phase = SERVICE;
        self.handles = Handles::default();
        self.cccd = 0;
        #[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
        driver.enter(super::lifecycle::SERVICE);
        let status = driver.discover(conn, generation, SERVICE_UUID);
        if status == 0 {
            DISCOVERING
        } else {
            self.setup_failed(status)
        }
    }
}

impl Gatt {
    pub(super) fn exchange(
        &mut self,
        conn: u16,
        generation: u32,
        now: u64,
        timeout: u64,
        already: Option<i32>,
        driver: &Ops,
    ) -> i32 {
        if already == Some(0) || !self.prepare(conn, generation, now, timeout) {
            return -1;
        }
        let result = driver.exchange(conn, generation);
        if already == Some(result) {
            // Keep the original deadline while waiting for the peer event.
            self.setup = PEER_PENDING;
            return 0;
        }
        if result != 0 {
            self.setup_failed(result);
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn mtu_result(
        &mut self,
        conn: u16,
        generation: u32,
        at: u64,
        status: i32,
        mtu: u16,
        minimum: u16,
        invalid: i32,
        timeout: i32,
        ops: Option<&Ops>,
    ) -> u32 {
        self.apply_mtu(
            MTU_PENDING,
            conn,
            generation,
            at,
            status,
            mtu,
            minimum,
            invalid,
            timeout,
            ops,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn peer_mtu(
        &mut self,
        conn: u16,
        generation: u32,
        e: &Evidence,
        att: u16,
        minimum: u16,
        invalid: i32,
        timeout: i32,
        ops: Option<&Ops>,
    ) -> u32 {
        if !e.matches(conn, generation, att, minimum) {
            return STALE;
        }
        self.apply_mtu(
            PEER_PENDING,
            conn,
            generation,
            e.observed,
            0,
            e.mtu,
            minimum,
            invalid,
            timeout,
            ops,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn begin_peer(
        &mut self,
        conn: u16,
        generation: u32,
        now: u64,
        wait: u64,
        e: &Evidence,
        att: u16,
        minimum: u16,
        invalid: i32,
        timeout: i32,
        ops: &Ops,
    ) -> i32 {
        if !e.matches(conn, generation, att, minimum) || !self.prepare(conn, generation, now, wait)
        {
            return -1;
        }
        if self.apply_mtu(
            MTU_PENDING,
            conn,
            generation,
            now,
            0,
            e.mtu,
            minimum,
            invalid,
            timeout,
            Some(ops),
        ) == DISCOVERING
        {
            0
        } else {
            self.error
        }
    }

    pub(super) fn expire(&mut self, now: u64, error: i32) -> bool {
        if !matches!(self.setup, MTU_PENDING | PEER_PENDING)
            || self.deadline == 0
            || now < self.deadline
        {
            return false;
        }
        self.setup_failed(error);
        true
    }

    pub(super) fn service(
        &mut self,
        status: i32,
        done: i32,
        uuid: u16,
        start: u16,
        end: u16,
        ops: &Ops,
    ) -> i32 {
        if self.phase != SERVICE {
            return -1;
        }
        let h = &mut self.handles;
        if status == 0 {
            if uuid == SERVICE_UUID && start != 0 && end >= start {
                h.service_start = start;
                h.service_end = end;
            }
            return 0;
        }
        if status != done || h.service_start == 0 || h.service_end < h.service_start {
            return self.fail(status);
        }
        self.phase = CHARACTERISTICS;
        #[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
        ops.enter(super::lifecycle::CHARACTERISTICS);
        let result =
            ops.characteristics(self.conn, self.generation, h.service_start, h.service_end);
        self.submitted(result)
    }
}

fn narrow_range(start: u16, end: &mut u16, next: u16) {
    if start != 0 && next > start && (*end == 0 || next - 1 < *end) {
        *end = next - 1;
    }
}

impl Gatt {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn characteristic(
        &mut self,
        status: i32,
        done: i32,
        uuid: u16,
        definition: u16,
        value: u16,
        props: u16,
        notify: u16,
        write: u16,
        ops: &Ops,
    ) -> i32 {
        if self.phase != CHARACTERISTICS {
            return -1;
        }
        let h = &mut self.handles;
        if status == 0 {
            if definition == 0 || value <= definition {
                return self.fail(-1);
            }
            if uuid == NOTIFY_UUID {
                if props & notify == 0 {
                    return self.fail(-1);
                }
                h.notify_def = definition;
                h.notify = value;
            } else if uuid == COMMAND_UUID {
                if props & write == 0 {
                    return self.fail(-1);
                }
                h.command_def = definition;
                h.command = value;
                h.command_notify = props & notify != 0;
            }
            narrow_range(h.notify_def, &mut h.notify_end, definition);
            narrow_range(h.command_def, &mut h.command_end, definition);
            return 0;
        }
        if status != done || h.notify == 0 || h.command == 0 {
            return self.fail(status);
        }
        if h.notify_end == 0 {
            h.notify_end = h.service_end;
        }
        if h.command_end == 0 {
            h.command_end = h.service_end;
        }
        // NimBLE searches after the characteristic value handle.
        if h.notify > h.notify_end {
            return self.fail(-1);
        }
        self.phase = DESCRIPTORS;
        #[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
        ops.enter(super::lifecycle::CCCD);
        let result = ops.descriptors(self.conn, self.generation, h.notify, h.notify_end, 0);
        self.submitted(result)
    }

    pub(super) fn descriptor(
        &mut self,
        status: i32,
        done: i32,
        source: u16,
        uuid: u16,
        handle: u16,
        ops: &Ops,
    ) -> i32 {
        if self.phase != DESCRIPTORS {
            return -1;
        }
        let h = &self.handles;
        if status == 0 {
            if source == h.notify
                && uuid == CCCD_UUID
                && handle > h.notify
                && handle <= h.notify_end
            {
                self.cccd = handle;
            }
            return 0;
        }
        if status != done || self.cccd == 0 {
            return self.fail(status);
        }
        #[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
        if !ops.enter(super::lifecycle::SUBSCRIBE) {
            return self.fail(ops.invalid_state);
        }
        self.phase = SUBSCRIBING;
        self.submitted(ops.subscribe(self.conn, self.generation, self.cccd, 0, &NOTIFICATIONS))
    }

    pub(super) fn subscribed(&mut self, status: i32) -> bool {
        if self.phase != SUBSCRIBING {
            return false;
        }
        self.phase = if status == 0 { READY } else { FAILED };
        status == 0
    }
}

const PROBE_DISCOVERING: u32 = 1;
const PROBE_SUBSCRIBING: u32 = 2;
const PROBE_COMPLETE: u32 = 3;
const PROBE_FAILED: u32 = 4;

impl Gatt {
    pub(super) fn probe(&mut self, id: u32, ops: &Ops) -> i32 {
        let h = &mut self.handles;
        if id == 0
            || self.phase != READY
            || !h.command_notify
            || h.command == 0
            || h.command_end < h.command
        {
            return -1;
        }
        h.command_cccd = 0;
        h.probe_id = id;
        h.probe_phase = PROBE_DISCOVERING;
        let result = ops.descriptors(self.conn, self.generation, h.command, h.command_end, id);
        if result != 0 {
            h.probe_phase = PROBE_FAILED;
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn probe_descriptor(
        &mut self,
        status: i32,
        done: i32,
        source: u16,
        uuid: u16,
        handle: u16,
        id: u32,
        ops: &Ops,
    ) -> i32 {
        let h = &mut self.handles;
        if h.probe_phase != PROBE_DISCOVERING || h.probe_id != id {
            return -1;
        }
        if status == 0 {
            if source == h.command
                && uuid == CCCD_UUID
                && handle > h.command
                && handle <= h.command_end
            {
                h.command_cccd = handle;
            }
            return 0;
        }
        if status != done || h.command_cccd == 0 {
            h.probe_phase = PROBE_FAILED;
            return if status == done { -1 } else { status };
        }
        h.probe_phase = PROBE_SUBSCRIBING;
        let result = ops.subscribe(
            self.conn,
            self.generation,
            h.command_cccd,
            id,
            &NOTIFICATIONS,
        );
        if result != 0 {
            h.probe_phase = PROBE_FAILED;
        }
        result
    }

    pub(super) fn probe_subscribed(&mut self, id: u32, status: i32) -> bool {
        let h = &mut self.handles;
        if h.probe_id != id || h.probe_phase != PROBE_SUBSCRIBING {
            return false;
        }
        h.probe_phase = if status == 0 {
            PROBE_COMPLETE
        } else {
            PROBE_FAILED
        };
        status == 0
    }
}

#[cfg(not(target_arch = "xtensa"))]
const _: () = {
    assert!(size_of::<Gatt>() == 64);
    assert!(core::mem::offset_of!(Gatt, handles) == 32);
    assert!(core::mem::offset_of!(Gatt, cccd) == 60);
    assert!(size_of::<Evidence>() == 24);
};
