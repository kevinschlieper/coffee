//! Synchronous IDF operations and a short, exclusive loan of the command
//! ledger. The host supplies the same lock contract as the board.
use super::{receipts::Commands, with_commands_locked};
use crate::control::{Core, Event, RequestLedger};
use crate::snapshots::UartTransfer;
use core::{
    cell::UnsafeCell,
    mem::MaybeUninit,
    sync::atomic::{AtomicBool, Ordering},
};

pub(super) struct Scratch {
    pub(super) event: MaybeUninit<Event>,
    pub(super) raw: [u8; 64],
}

struct Slot {
    active: AtomicBool,
    buffers: UnsafeCell<(UartTransfer, Scratch)>,
}

// SAFETY: run_worker acquires the direction once at task entry. Neither
// buffer escapes the synchronous call and re-entry cannot take the slot.
unsafe impl Sync for Slot {}

static SLOTS: [Slot; 2] = [const {
    Slot {
        active: AtomicBool::new(false),
        buffers: UnsafeCell::new((
            UartTransfer::EMPTY,
            Scratch {
                event: MaybeUninit::uninit(),
                raw: [0; 64],
            },
        )),
    }
}; 2];

fn run_worker(mut endpoint: Endpoint) {
    let Some(slot) = SLOTS.get(endpoint.port()) else {
        return;
    };
    if slot.active.swap(true, Ordering::Acquire) {
        return;
    }
    // SAFETY: the acquire above excludes every other worker of this
    // direction, including callbacks that try to start it recursively.
    let (transfer, scratch) = unsafe { &mut *slot.buffers.get() };
    endpoint.work(transfer, scratch);
    slot.active.store(false, Ordering::Release);
}

#[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
#[repr(C)]
struct Access {
    time_us: u64,
}

#[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
impl Access {
    const EMPTY: Self = Self { time_us: 0 };
}
include!(concat!(env!("OUT_DIR"), "/worker_commands.rs"));

#[derive(Default)]
#[cfg_attr(not(any(target_arch = "xtensa", feature = "machine-host")), repr(C))]
pub(super) struct Metrics {
    pub(super) rx_us: u64,
    pub(super) end_us: u64,
    pub(super) wait_us: u64,
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    bytes: *const u8,
    pub(super) length: usize,
    pub(super) count: usize,
    pub(super) target: u32,
    pub(super) ticks: u32,
    pub(super) origin: u8,
    pub(super) flags: u8,
    pub(super) complete: bool,
    pub(super) measured: bool,
    pub(super) enqueued: bool,
}

impl Metrics {
    pub(super) fn new(target: u32, rx_us: u64, origin: u8, length: usize) -> Self {
        Self {
            target,
            rx_us,
            origin,
            length,
            ..Self::default()
        }
    }
}

#[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
type Transmit = extern "C" fn(u32, u8, &Metrics, Option<&Event>) -> i32;

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
unsafe extern "C" {
    safe fn coffee_uart_worker_time() -> u64;
    safe fn coffee_uart_worker_free() -> u32;
    safe fn coffee_uart_wait_tick();
    fn coffee_uart_lock_state(enter: bool);
    fn coffee_uart_read_chunk(port: u32, data: *mut u8, capacity: u32) -> i32;
    fn coffee_uart_write_chunk(port: u32, data: *const u8, length: u32) -> i32;
}
#[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
type Service = extern "C" fn(u32, u8, &mut UartTransfer) -> i32;

#[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
type Frame = extern "C" fn(u32, u8, &mut Access) -> i32;

pub(super) type Queue = core::ptr::NonNull<core::ffi::c_void>;

#[derive(Default)]
pub(super) struct Receiver {
    pub(super) set: Option<Queue>,
    pub(super) commands: Option<Queue>,
    pub(super) events: Option<Queue>,
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
impl Receiver {
    fn next(&self, op: u8, transfer: &mut UartTransfer) -> i32 {
        unsafe extern "C" {
            fn coffee_uart_select(set: Queue, wait_ms: u32) -> Option<Queue>;
            fn coffee_uart_receive_command(queue: Queue, transfer: &mut UartTransfer) -> bool;
            fn coffee_uart_receive_event(queue: Queue, fault: &mut u8) -> u8;
        }
        // SAFETY: the grant pins these three handles until completion.
        // A failed join leaves the entire queue set intact.
        i32::from(self.receive(
            op,
            transfer,
            |set, wait| unsafe { coffee_uart_select(set, wait) },
            |queue, item| unsafe { coffee_uart_receive_command(queue, item) },
            |queue, fault| unsafe { coffee_uart_receive_event(queue, fault) },
        ))
    }
}

#[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_uart_receive(
    set: Option<Queue>,
    commands: Option<Queue>,
    events: Option<Queue>,
    op: u8,
    transfer: &mut UartTransfer,
    select: extern "C" fn(Queue, u32) -> Option<Queue>,
    command: extern "C" fn(Queue, &mut UartTransfer) -> bool,
    event: extern "C" fn(Queue, &mut u8) -> u8,
) -> u8 {
    Receiver {
        set,
        commands,
        events,
    }
    .receive(
        op,
        transfer,
        |set, wait| select(set, wait),
        |queue, item| command(queue, item),
        |queue, fault| event(queue, fault),
    )
}

pub(super) struct Endpoint {
    direction: u32,
    #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
    pub(super) queues: Receiver,
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    service: Service,
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    control: Frame,
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    tx: Transmit,
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
fn run_flags() -> u8 {
    crate::client_adapter::workspace::with_run(|_, run| run.flags())
}

impl Endpoint {
    #[inline(always)]
    pub(super) fn io(&self, op: u8, transfer: &mut UartTransfer) -> i32 {
        #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
        if matches!(op, WAIT | POLL | CANCEL) {
            return self.queues.next(op, transfer);
        }
        #[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
        match op {
            TAKE => return i32::from(super::lifecycle::lease_adapter::start(self.port())),
            FINISH => return i32::from(super::lifecycle::lease_adapter::finish(self.port())),
            _ => {}
        }
        #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
        match op {
            WAIT_START => return i32::from(super::lifecycle::events::wait_start()),
            START => return i32::from(run_flags()),
            STOP => return i32::from(run_flags() & STOPPING != 0),
            RUNNING => return i32::from(crate::client_adapter::workspace::running()),
            TX_FAULT => {
                crate::client::workspace::stop_workers(transfer.fault);
                return 1;
            }
            _ => {}
        }
        #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
        {
            (self.service)(self.direction, op, transfer)
        }
        #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
        match op {
            SAMPLE => coffee_uart_worker_free() as i32,
            ENTER | LEAVE => {
                // SAFETY: locked() pairs both operations without yielding.
                unsafe { coffee_uart_lock_state(op == ENTER) };
                1
            }
            PAUSE => {
                coffee_uart_wait_tick();
                1
            }
            READ => {
                let bytes = &mut transfer.bytes;
                // SAFETY: the driver's nonblocking read borrows the worker's
                // entire exclusive buffer and cannot retain it.
                let count = unsafe {
                    coffee_uart_read_chunk(self.direction, bytes.as_mut_ptr(), bytes.len() as u32)
                };
                if count > 0 {
                    transfer.time_us = self.now();
                }
                count
            }
            _ => 0,
        }
    }

    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    fn frame_io(&self, op: u8, access: &mut Access) -> i32 {
        (self.control)(self.direction, op, access)
    }

    #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
    pub(super) fn borrow<T>(
        &self,
        publish: bool,
        op: impl FnOnce(&mut Core, &mut RequestLedger) -> T,
    ) -> Option<T> {
        crate::control::signal_adapter::transaction(|core, ledger| (op(core, ledger), publish))
    }

    // Isolated traces inject a lock failure or re-enter from a driver.
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    pub(super) fn borrow<T>(
        &self,
        publish: bool,
        op: impl FnOnce(&mut Core, &mut RequestLedger) -> T,
    ) -> Option<T> {
        let mut access = Access::EMPTY;
        if self.frame_io(BORROW, &mut access) == 0 {
            return None;
        }
        // SAFETY: BORROW and RETURN bracket this exclusive operation.
        // Firmware and host workers use the same Rust-resident core.
        let result = unsafe {
            crate::control::storage_adapter::apply(
                |enter| {
                    self.frame_io(if enter { ENTER } else { LEAVE }, &mut access);
                },
                |core, ledger| (op(core, ledger), publish),
            )
        };
        self.frame_io(RETURN, &mut access);
        result
    }

    #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
    pub(super) fn now(&self) -> u64 {
        coffee_uart_worker_time()
    }

    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    // A clock sample needs a second Access while the control loan
    // is live. Keep that temporary off the frame parser's call path.
    #[inline(never)]
    pub(super) fn now(&self) -> u64 {
        let mut access = Access::EMPTY;
        self.frame_io(CLOCK, &mut access);
        access.time_us
    }

    #[inline(always)]
    pub(super) fn driver(&self, op: u8, tx: &Metrics) -> i32 {
        #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
        match op {
            TX_TICKS => return super::tx_adapter::ticks(tx.ticks) as i32,
            TX_LOCK | TX_UNLOCK => {
                return super::tx_adapter::mutex(tx.target, op == TX_LOCK, tx.ticks)
                    .map_or(-1, i32::from);
            }
            TX_STATE => return i32::from(run_flags()),
            RUNNING => return i32::from(crate::client_adapter::workspace::running()),
            _ => {}
        }
        #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
        {
            (self.tx)(self.direction, op, tx, None)
        }
        #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
        match op {
            TX_ENTER | TX_LEAVE => {
                // SAFETY: claimed() and traffic() pair both operations.
                unsafe { coffee_uart_lock_state(op == TX_ENTER) };
                1
            }
            PAUSE => {
                coffee_uart_wait_tick();
                1
            }
            _ => -1,
        }
    }

    pub(super) fn bytes(&self, op: u8, metrics: &mut Metrics, data: &[u8]) -> i32 {
        #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
        {
            if op != TX_WRITE {
                return -1;
            }
            // SAFETY: the TX FIFO copies at most this chunk synchronously.
            unsafe { coffee_uart_write_chunk(metrics.target, data.as_ptr(), data.len() as u32) }
        }
        #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
        {
            metrics.bytes = data.as_ptr();
            metrics.length = data.len();
            let result = self.driver(op, metrics);
            metrics.bytes = core::ptr::null();
            result
        }
    }

    // Only the small, standalone driver witnesses observe these through
    // callbacks. Both the board and replay publish directly into history.
    pub(super) fn capture_control(&self, tx: &Metrics, event: &Event) {
        #[cfg(any(target_arch = "xtensa", feature = "history-host"))]
        super::capture::history::control(event, tx.count, tx.end_us, tx.flags);
        #[cfg(not(any(target_arch = "xtensa", feature = "history-host")))]
        (self.tx)(self.direction, TX_CONTROL, tx, Some(event));
    }
    pub(super) fn capture_raw(&self, tx: &mut Metrics, data: &[u8]) {
        #[cfg(any(target_arch = "xtensa", feature = "history-host"))]
        super::capture::history::raw(self.direction as u8, tx, data);
        #[cfg(not(any(target_arch = "xtensa", feature = "history-host")))]
        self.bytes(TX_RAW, tx, data);
    }

    pub(super) fn claimed(&self, tx: &Metrics) -> bool {
        self.driver(TX_ENTER, tx);
        // SAFETY: the TX driver holds the same state lock as ENTER.
        let mask = unsafe { with_commands_locked(|state| state.owned()) };
        self.driver(TX_LEAVE, tx);
        mask & (1u8 << self.direction) != 0
    }

    pub(super) fn traffic(
        &self,
        tx: &Metrics,
        update: impl FnOnce(&mut crate::snapshots::UartTraffic),
    ) {
        self.driver(TX_ENTER, tx);
        // SAFETY: the transmit adapter holds the state lock.
        unsafe { super::traffic_adapter::locked(update) };
        self.driver(TX_LEAVE, tx);
    }

    #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
    pub(super) fn traffic_frame(&self, update: impl FnOnce(&mut crate::snapshots::UartTraffic)) {
        // SAFETY: the same lock guards the command and traffic ledgers.
        unsafe {
            coffee_uart_lock_state(true);
            super::traffic_adapter::locked(update);
            coffee_uart_lock_state(false);
        }
    }

    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    pub(super) fn traffic_frame(&self, update: impl FnOnce(&mut crate::snapshots::UartTraffic)) {
        let mut access = Access::EMPTY;
        self.frame_io(ENTER, &mut access);
        // SAFETY: the frame adapter holds the state lock.
        unsafe { super::traffic_adapter::locked(update) };
        self.frame_io(LEAVE, &mut access);
    }

    pub(super) fn port(&self) -> usize {
        self.direction as usize
    }

    pub(super) fn locked<T>(
        &self,
        transfer: &mut UartTransfer,
        op: impl FnOnce(&mut Commands, &UartTransfer) -> T,
    ) -> T {
        self.io(ENTER, transfer);
        // SAFETY: ENTER acquires the UART state lock used by both workers
        // and the client. The closure returns only detached results.
        let result = unsafe {
            transfer.run_generation = super::run_adapter::locked(|run| run.generation());
            with_commands_locked(|state| op(state, transfer))
        };
        self.io(LEAVE, transfer);
        result
    }
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
#[unsafe(no_mangle)]
pub extern "C" fn coffee_uart_worker_task(direction: *mut core::ffi::c_void) {
    // IDF passes an integer task argument, never a pointer into the
    // supervisor's stack or a borrowed session descriptor.
    run_worker(Endpoint {
        queues: Default::default(),
        direction: direction.addr() as u32,
    });
}

#[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_uart_worker(
    direction: u32,
    service: Service,
    control: Frame,
    tx: Transmit,
) {
    run_worker(Endpoint {
        direction,
        service,
        control,
        tx,
    });
}
