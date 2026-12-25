//! Only the machine can install a TX mutex. Plan publication and both
//! workers use the same per-port handles as the supervisor's final drain.
use crate::control::storage_adapter::BootMutex;
use core::{ffi::c_void, ptr::NonNull};

static TX: [BootMutex; 2] = [const { BootMutex::new() }; 2];

unsafe extern "C" {
    safe fn coffee_uart_ticks(ms: u32) -> u32;
    fn coffee_control_transmit(mutex: NonNull<c_void>, acquire: bool, ticks: u32) -> bool;
}

#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
#[inline(always)]
pub(super) fn install(port: u32) -> bool {
    TX.get(port as usize).is_some_and(BootMutex::install)
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_tx_install(first: *mut c_void, second: *mut c_void) {
    // SAFETY: the stand-alone control trace has no workers in flight.
    unsafe {
        TX[0].fixture(first);
        TX[1].fixture(second);
    }
}

pub(super) fn mutex(port: u32, acquire: bool, ticks: u32) -> Option<bool> {
    let mutex = TX.get(port as usize)?.handle()?;
    // SAFETY: these handles are permanent. No Rust borrow crosses a wait.
    Some(unsafe { coffee_control_transmit(mutex, acquire, ticks) })
}

pub(crate) fn transmit(port: u8, acquire: bool) -> bool {
    const API_TIMEOUT_MS: u32 = 8000;
    let ticks = if acquire {
        coffee_uart_ticks(API_TIMEOUT_MS)
    } else {
        0
    };
    mutex(u32::from(port), acquire, ticks) == Some(true)
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(super) fn ticks(ms: u32) -> u32 {
    coffee_uart_ticks(ms)
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
unsafe extern "C" {
    pub(super) safe fn coffee_uart_tick_count() -> u32;
    pub(super) safe fn coffee_uart_wait_tx(port: u32, ticks: u32) -> bool;
}
