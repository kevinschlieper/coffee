//! The storage task owns the media lease and database workspace from startup.
//! Each call borrows them synchronously for one bounded operation. The native
//! side never decides which queue, retry or maintenance step runs next.
#[cfg(any(target_arch = "xtensa", feature = "sqlite-host"))]
mod admission;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
mod card_adapter;
mod corrections;
mod corrections_adapter;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
mod status_adapter;
pub(crate) use corrections::Corrections;
pub(crate) use corrections_adapter::held as with_corrections_locked;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) use corrections_adapter::learning_locked;
#[cfg(any(target_arch = "xtensa", feature = "sqlite-host"))]
mod database;
#[cfg(any(target_arch = "xtensa", feature = "sqlite-host"))]
mod debug;
#[cfg(any(target_arch = "xtensa", feature = "delivery-host"))]
mod delivery;
#[cfg(any(target_arch = "xtensa", feature = "delivery-host"))]
mod delivery_adapter;
mod events;
#[cfg(any(
    target_arch = "xtensa",
    feature = "logs-host",
    feature = "delivery-host"
))]
mod failure_adapter;
#[cfg(any(
    target_arch = "xtensa",
    feature = "logs-host",
    feature = "delivery-host"
))]
mod failures;
#[cfg(any(target_arch = "xtensa", feature = "logs-host"))]
mod file_adapter;
#[cfg(any(target_arch = "xtensa", feature = "delivery-host"))]
mod fit;
#[cfg(any(target_arch = "xtensa", feature = "delivery-host"))]
mod fit_adapter;
#[cfg(any(
    target_arch = "xtensa",
    feature = "logs-host",
    feature = "delivery-host",
    feature = "update-host",
    feature = "pump-host"
))]
pub(crate) mod health;
#[cfg(any(
    target_arch = "xtensa",
    feature = "logs-host",
    feature = "delivery-host",
    feature = "update-host",
    feature = "pump-host"
))]
mod health_adapter;
#[cfg(any(
    target_arch = "xtensa",
    feature = "logs-host",
    feature = "event-host",
    feature = "queue-host"
))]
pub(crate) mod ports_adapter;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) use health_adapter::bind_locked;
#[cfg(any(target_arch = "xtensa", feature = "sqlite-host"))]
mod history;
mod json;
#[cfg(not(target_arch = "xtensa"))]
mod json_adapter;
#[cfg(any(target_arch = "xtensa", feature = "sqlite-host"))]
mod learning;
#[cfg(any(target_arch = "xtensa", feature = "logs-host"))]
mod log_adapter;
#[cfg(any(target_arch = "xtensa", feature = "logs-host"))]
pub(crate) mod logs;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
mod media;
#[cfg(any(target_arch = "xtensa", feature = "sqlite-host"))]
mod queries;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
mod query;
#[cfg(any(target_arch = "xtensa", feature = "sqlite-host"))]
mod recipes;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
mod request;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
mod request_adapter;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) const JOB_BYTES: usize = size_of::<request_adapter::Request>();
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
mod resource_adapter;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) mod resources;
#[cfg(any(feature = "machine-host", target_arch = "xtensa"))]
mod restore;
#[cfg(any(target_arch = "xtensa", feature = "sqlite-host"))]
mod schema;
#[cfg(any(target_arch = "xtensa", feature = "sqlite-host"))]
mod sqlite_adapter;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
mod task;
#[cfg(any(target_arch = "xtensa", feature = "sqlite-host"))]
mod vfs;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
mod worker_adapter;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) use worker_adapter::{BLOCK_BYTES, bind_json};

// All storage status codes are signed 32-bit values. The maximum width
// includes the sign of i32::MIN.
#[cfg(any(feature = "sqlite-host", target_arch = "xtensa"))]
fn number(out: &mut [u8; 11], code: i32) -> &[u8] {
    let mut value = code.unsigned_abs();
    let mut digits = out.iter_mut().rev();
    for byte in digits.by_ref() {
        *byte = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    if code < 0 {
        if let Some(byte) = digits.next() {
            *byte = b'-';
        }
    }
    let count = digits.len();
    out.get(count..).unwrap_or_default()
}

// Both JSON replies and VFS diagnostics write decimal values into bounded
// storage. This also handles the unsigned magnitude of i64::MIN.
#[inline(always)]
fn digits(out: &mut [u8; 20], mut value: u64) -> &[u8] {
    let mut digits = out.iter_mut().rev();
    for digit in digits.by_ref() {
        let q = value / 10;
        *digit = b'0' + (value - q * 10) as u8;
        value = q;
        if value == 0 {
            break;
        }
    }
    let start = digits.len();
    out.get(start..).unwrap_or_default()
}
