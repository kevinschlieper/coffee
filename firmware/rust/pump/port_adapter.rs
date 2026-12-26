//! Synchronous Port A calls on non-copyable handles. A failed release
//! returns its token for retry. The board and replay supply the same ABI.
use super::port::{self, Buffers};
use crate::{pressure::Converter, snapshots::PumpPower};
use core::{
    cell::UnsafeCell,
    ffi::c_void,
    mem::MaybeUninit,
    ptr::NonNull,
    sync::atomic::{AtomicBool, Ordering},
};

pub(super) mod readings;
type Handle = NonNull<c_void>;
pub(super) struct Bus(Handle);
pub(super) struct Dimmer(Handle);
pub(super) struct Adc(Handle);

unsafe extern "C" {
    safe fn coffee_bus_create() -> Option<Handle>;
    fn coffee_bus_attach(bus: Handle, adc: bool) -> Option<Handle>;
    fn coffee_bus_remove(device: Handle) -> i32;
    fn coffee_bus_destroy(bus: Handle) -> i32;
    safe fn coffee_bus_reset_pins() -> i32;
    fn coffee_bus_read(device: Handle, reg: u8, out: &mut u8) -> i32;
    fn coffee_bus_write(device: Handle, reg: u8, value: u8) -> i32;
    fn coffee_bus_probe(bus: Handle, address: u16) -> i32;
    safe fn coffee_bus_invalid_state() -> i32;
    fn pump_pressure_start_conversion(device: Handle) -> i32;
    fn pump_pressure_read_conversion(device: Handle, output: &mut [u8; 3]) -> i32;
    safe fn pump_clock() -> u64;
    fn pump_uart(action: u8, bytes: *const u8, argument: u32) -> i32;
    safe fn pump_preference(mode: u8) -> i32;
    fn pump_power_sample(sample: &mut PumpPower);
    safe fn pump_delay(micros: u64);
    safe fn pump_wait(micros: u64) -> bool;
}

impl Bus {
    pub(super) fn create() -> Option<Self> {
        coffee_bus_create().map(Self)
    }
    pub(super) fn dimmer(&self) -> Option<Dimmer> {
        unsafe { coffee_bus_attach(self.0, false) }.map(Dimmer)
    }
    pub(super) fn adc(&self) -> Option<Adc> {
        unsafe { coffee_bus_attach(self.0, true) }.map(Adc)
    }
    pub(super) fn probe(&self, address: u16) -> i32 {
        unsafe { coffee_bus_probe(self.0, address) }
    }
    pub(super) fn destroy(self) -> Result<(), Self> {
        if unsafe { coffee_bus_destroy(self.0) } == 0 {
            Ok(())
        } else {
            Err(self)
        }
    }
}

impl Dimmer {
    pub(super) fn read(&self, reg: u8, value: &mut u8) -> i32 {
        unsafe { coffee_bus_read(self.0, reg, value) }
    }
    pub(super) fn write(&self, reg: u8, value: u8) -> i32 {
        unsafe { coffee_bus_write(self.0, reg, value) }
    }
    pub(super) fn remove(self) -> Result<(), Self> {
        if unsafe { coffee_bus_remove(self.0) } == 0 {
            Ok(())
        } else {
            Err(self)
        }
    }
}

impl Adc {
    pub(super) fn remove(self) -> Result<(), Self> {
        if unsafe { coffee_bus_remove(self.0) } == 0 {
            Ok(())
        } else {
            Err(self)
        }
    }
}

impl Converter for Adc {
    fn start(&self) -> Option<i32> {
        Some(unsafe { pump_pressure_start_conversion(self.0) })
    }
    fn read(&self, output: &mut [u8; 3]) -> Option<i32> {
        Some(unsafe { pump_pressure_read_conversion(self.0, output) })
    }
}

pub(super) fn invalid_state() -> i32 {
    coffee_bus_invalid_state()
}
pub(super) fn reset_pins() -> bool {
    coffee_bus_reset_pins() == 0
}
pub(super) fn clock() -> u64 {
    pump_clock()
}
pub(super) fn selection(mode: u8) -> i32 {
    pump_preference(mode)
}
pub(super) fn power(sample: &mut PumpPower) {
    unsafe { pump_power_sample(sample) }
}
pub(super) fn delay(micros: u64) {
    pump_delay(micros)
}
pub(super) fn wait(micros: u64) -> bool {
    pump_wait(micros)
}

// The standalone parity trace scripts the other owners. The complete
// machine replay and firmware call those Rust owners directly.
#[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
pub(super) fn scripted(operation: u8, turn: &mut crate::snapshots::PumpTurn, timeout: u32) -> i32 {
    unsafe extern "C" {
        fn pump_test_request(
            operation: u8,
            turn: &mut crate::snapshots::PumpTurn,
            timeout: u32,
        ) -> i32;
    }
    unsafe { pump_test_request(operation, turn, timeout) }
}

pub(super) fn uart(action: u8, argument: u32) -> i32 {
    // All operations except transmit ignore the buffer.
    if action == port::TRANSMIT {
        return 0;
    }
    unsafe { pump_uart(action, core::ptr::null(), argument) }
}
pub(super) fn transmit(bytes: &[u8]) -> bool {
    // The slice covers exactly the bytes borrowed during this call.
    unsafe { pump_uart(port::TRANSMIT, bytes.as_ptr(), bytes.len() as u32) != 0 }
}

// Borrow the buffers for the task lifetime, including all transfer waits.
// SAFETY: ACTIVE is acquired before initialization. No reference is kept by
// the driver. Only a host adapter can finish and release the slot.
struct Slot(UnsafeCell<MaybeUninit<Buffers>>);
unsafe impl Sync for Slot {}
static ACTIVE: AtomicBool = AtomicBool::new(false);
static SLOT: Slot = Slot(UnsafeCell::new(MaybeUninit::uninit()));

// Only the firmware and the worker replay link the task entry. Unit
// libraries for storage and codec tests have no sensor queue or task lock.
#[cfg_attr(
    any(
        target_arch = "xtensa",
        feature = "dimmer-host",
        feature = "machine-host"
    ),
    unsafe(no_mangle)
)]
#[cfg_attr(
    not(any(
        target_arch = "xtensa",
        feature = "dimmer-host",
        feature = "machine-host"
    )),
    allow(dead_code)
)]
pub extern "C" fn coffee_pump_task(_argument: *mut c_void) {
    if ACTIVE.swap(true, Ordering::Acquire) {
        return;
    }
    // SAFETY: the single owner has exclusive use of this storage.
    let slot = unsafe { &mut *SLOT.0.get() };
    let released = port::run(slot);
    if released {
        ACTIVE.store(false, Ordering::Release);
    }
}
