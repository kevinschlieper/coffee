//! Bookoo BLE advertisements, notification handoff, filtering and live state.

#[cfg(any(
    all(target_arch = "xtensa", feature = "ble-diagnostics"),
    feature = "scale-host"
))]
mod capture;
#[cfg(any(
    all(target_arch = "xtensa", feature = "ble-diagnostics"),
    feature = "scale-host"
))]
mod capture_adapter;
#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
mod client;
#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
mod client_adapter;
#[cfg(any(not(target_arch = "xtensa"), feature = "ble-diagnostics"))]
mod diagnostics;
#[cfg(any(not(target_arch = "xtensa"), feature = "ble-diagnostics"))]
mod diagnostics_adapter;
mod gatt;
mod gatt_adapter;
#[cfg(not(target_arch = "xtensa"))]
mod gatt_host;
mod handoff;
mod handoff_adapter;
mod lifecycle;
mod lifecycle_adapter;
#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
mod manager;
#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
mod manager_adapter;
mod probe;
#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
mod publication;
#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
mod publication_adapter;
pub(crate) mod quality;
#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
mod report;
#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
mod report_adapter;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) use report_adapter::coffee_ble_output_stop_snapshot;
#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
mod start;
#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
mod start_adapter;
mod tare;
pub(crate) mod timer;
pub(crate) mod timer_adapter;
#[cfg(any(not(target_arch = "xtensa"), feature = "ble-diagnostics"))]
mod trace;
#[cfg(any(not(target_arch = "xtensa"), feature = "ble-diagnostics"))]
mod trace_adapter;

const CAPACITY: usize = 8;
mod samples;
#[cfg(not(target_arch = "xtensa"))]
mod samples_host;
#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
use samples::{Event, Processor};
use samples::{FRAME_BYTES, Live, RawFrame, Snapshot};
