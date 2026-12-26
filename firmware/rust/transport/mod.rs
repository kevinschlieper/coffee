//! Two-port UART transport. Field layout and result codes follow transport_core.h.
use core::mem::MaybeUninit;

pub(crate) mod capture;
mod profile;
pub(crate) mod profile_adapter;
// Standalone ledger witnesses consume only the ticket operations.
#[cfg_attr(
    not(any(target_arch = "xtensa", feature = "workspace-host")),
    allow(dead_code)
)]
mod command {
    include!(concat!(env!("OUT_DIR"), "/command_admission.rs"));
}
pub(crate) mod receipt_adapter;
pub(crate) use receipt_adapter::locked as with_commands_locked;
mod receipts;
pub(crate) mod run;
pub(crate) mod run_adapter;
#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
pub(crate) mod submit;
#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
mod submit_adapter;
mod traffic;
mod traffic_adapter;
#[cfg(any(target_arch = "xtensa", feature = "requests-host"))]
pub(crate) mod tx_adapter;
mod worker;
mod worker_adapter;

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct UartConfig {
    id: u8,
    rx: i32,
    tx: i32,
    baudrate: i32,
    bits: i32,
    parity: i32,
    stop: i32,
    invert_rx: bool,
    invert_tx: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_owner_claim_mask(
    current: u32,
    occupied: u32,
    requested: u32,
    allowed: u32,
    new_mask: Option<&mut MaybeUninit<u32>>,
) -> bool {
    let Some(mask) = new_mask else {
        return false;
    };
    if requested == 0 || requested != allowed || (current | occupied) & requested != 0 {
        return false;
    }
    mask.write(current | requested);
    true
}

use crate::Context;

#[cfg(not(target_arch = "xtensa"))]
type Notify = extern "C" fn(Context);
#[cfg(not(target_arch = "xtensa"))]
type Check = extern "C" fn(Context) -> bool;

mod forward;
#[cfg(not(target_arch = "xtensa"))]
mod forward_adapter;
pub(crate) mod lifecycle;

// Shared transport_core.h strides on both host and Xtensa.
const _: () = {
    assert!(size_of::<capture::Record>() == 304);
    assert!(size_of::<capture::Event>() == 232);
    assert!(size_of::<capture::Batch>() == 3728);
    assert!(size_of::<capture::EventRing>() == 7440);
    assert!(size_of::<lifecycle::Lifecycle>() == 20);
    assert!(size_of::<UartConfig>() == 32);
};
