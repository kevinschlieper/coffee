//! Platform entry point, exclusive task storage and synchronous radio calls.
use super::gatt::Gatt;
use super::gatt_adapter::Ops;
use super::manager::{self, Batch};
use super::{CAPACITY, RawFrame};
use crate::inbox_adapter::queue::ScaleBuffer;
use crate::snapshots::RadioTurn;
use core::{
    cell::UnsafeCell,
    sync::atomic::{AtomicBool, Ordering},
};

// The notification batch and recorder events never enter the driver.
#[cfg(target_arch = "xtensa")]
unsafe extern "C" {
    safe fn coffee_slot_clock() -> u64;
    fn coffee_scale_startup(op: u8, turn: &mut RadioTurn) -> i32;
    fn coffee_scale_service(op: u8, turn: &mut RadioTurn) -> i32;
}

#[cfg(not(target_arch = "xtensa"))]
type Service = extern "C" fn(u8, &mut RadioTurn) -> i32;

#[repr(C)]
pub(super) struct Driver {
    #[cfg(not(target_arch = "xtensa"))]
    pub startup: extern "C" fn(u8, &mut RadioTurn) -> i32,
    #[cfg(not(target_arch = "xtensa"))]
    pub service: Service,
    pub(super) gatt: Ops,
}

#[cfg(target_arch = "xtensa")]
pub(super) fn clock_us() -> u64 {
    coffee_slot_clock()
}

impl Driver {
    #[inline(always)]
    pub(super) fn startup(&self, op: u8, turn: &mut RadioTurn) -> i32 {
        #[cfg(not(target_arch = "xtensa"))]
        {
            (self.startup)(op, turn)
        }
        #[cfg(target_arch = "xtensa")]
        // SAFETY: initialization returns before this turn is reused.
        unsafe {
            coffee_scale_startup(op, turn)
        }
    }
    #[inline(always)]
    pub(super) fn service(&self, op: u8, turn: &mut RadioTurn) -> i32 {
        #[cfg(not(target_arch = "xtensa"))]
        {
            (self.service)(op, turn)
        }
        #[cfg(target_arch = "xtensa")]
        // SAFETY: the owner lends the turn for one synchronous operation.
        unsafe {
            coffee_scale_service(op, turn)
        }
    }
}

// Only the single manager may borrow these buffers. Keeping the driver
// turn beside the batch avoids retaining a large frame through discovery,
// publication and notification. The producer uses a separate handoff ring.
struct Buffers {
    gatt: core::mem::MaybeUninit<Gatt>,
    outbox: ScaleBuffer,
    turn: RadioTurn,
    batch: Batch,
    processor: core::mem::MaybeUninit<super::Processor>,
}
struct Slot(UnsafeCell<Buffers>);
// SAFETY: ACTIVE guards the only access for the entire manager lifetime.
unsafe impl Sync for Slot {}
static ACTIVE: AtomicBool = AtomicBool::new(false);
static SLOT: Slot = Slot(UnsafeCell::new(Buffers {
    gatt: core::mem::MaybeUninit::uninit(),
    outbox: ScaleBuffer::new(),
    turn: RadioTurn::EMPTY,
    batch: [RawFrame::EMPTY; CAPACITY],
    processor: core::mem::MaybeUninit::uninit(),
}));

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_task(
    #[cfg(target_arch = "xtensa")] _argument: crate::Context,
    #[cfg(not(target_arch = "xtensa"))] driver: &Driver,
) {
    #[cfg(target_arch = "xtensa")]
    let driver = &Driver {
        gatt: Ops {
            invalid_state: manager::INVALID_STATE,
        },
    };
    if ACTIVE.swap(true, Ordering::Acquire) {
        return;
    }
    super::start_adapter::enter();
    // SAFETY: this task exclusively acquired the slot above.
    let Buffers {
        turn,
        batch,
        gatt,
        outbox,
        processor,
    } = unsafe { &mut *SLOT.0.get() };
    // Only the host can start the same manager again within one boot.
    #[cfg(not(target_arch = "xtensa"))]
    {
        *turn = RadioTurn::EMPTY;
    }
    // Discovery state, the queue item and filter history belong to the
    // single manager and stay off its stack across driver calls.
    manager::run(
        driver,
        turn,
        batch,
        gatt.write(Gatt::default()),
        outbox,
        processor.write(super::Processor::default()),
    );
    #[cfg(not(target_arch = "xtensa"))]
    ACTIVE.store(false, Ordering::Release);
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_scale_host_tare(driver: &Driver, turn: &mut RadioTurn, loss: i32) {
    manager::host_tare(driver, turn, loss)
}
