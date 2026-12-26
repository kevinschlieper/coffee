//! The pump worker publishes detached observations. Admission, drive status
//! and telemetry take the same short lock and never access the live driver.
#[cfg(any(
    target_arch = "xtensa",
    feature = "dimmer-host",
    feature = "machine-host"
))]
use crate::pressure::Event;
use crate::{pressure::Status, snapshots::Link};
use core::{cell::UnsafeCell, mem::MaybeUninit};

struct Readings {
    pressure: Status,
    link: Link,
}

struct Shared(UnsafeCell<Readings>);
// SAFETY: all access is under the data-plane lock. The pump driver
// never retains a reference to this cell across a call to another owner.
unsafe impl Sync for Shared {}
static STATE: Shared = Shared(UnsafeCell::new(Readings {
    pressure: Status::EMPTY,
    link: Link::EMPTY,
}));

#[cfg(any(
    target_arch = "xtensa",
    feature = "dimmer-host",
    feature = "machine-host"
))]
unsafe extern "C" {
    fn coffee_slot_lock(enter: bool);
}

unsafe fn locked<T>(f: impl FnOnce(&mut Readings) -> T) -> T {
    f(unsafe { &mut *STATE.0.get() })
}

pub(in crate::pump) unsafe fn with_link<T>(f: impl FnOnce(&mut Link) -> T) -> T {
    unsafe { locked(|state| f(&mut state.link)) }
}

#[cfg(any(
    target_arch = "xtensa",
    feature = "dimmer-host",
    feature = "machine-host"
))]
fn update<T>(f: impl FnOnce(&mut Readings) -> T) -> T {
    unsafe {
        coffee_slot_lock(true);
        let value = locked(f);
        coffee_slot_lock(false);
        value
    }
}

#[cfg(any(
    target_arch = "xtensa",
    feature = "dimmer-host",
    feature = "machine-host"
))]
pub(in crate::pump) fn link(link: &Link) {
    update(|state| state.link = *link);
}

#[cfg(any(
    target_arch = "xtensa",
    feature = "dimmer-host",
    feature = "machine-host"
))]
pub(in crate::pump) fn sample(status: &Status, event: Option<&Event>) {
    update(|state| state.pressure = *status);
    if let Some(event) = event {
        #[cfg(any(target_arch = "xtensa", feature = "sensor-host"))]
        crate::inbox::submit::pressure(event);
        #[cfg(not(any(target_arch = "xtensa", feature = "sensor-host")))]
        {
            // The standalone pump replay records the queue submissions.
            unsafe extern "C" {
                safe fn coffee_data_plane_pressure_event(event: &Event) -> bool;
            }
            coffee_data_plane_pressure_event(event);
        }
    }
}

#[cfg(any(target_arch = "xtensa", feature = "pump-api-host"))]
pub(in crate::pump) unsafe fn pending_locked() {
    unsafe { with_link(super::link::pending) }
}

#[cfg(any(
    target_arch = "xtensa",
    feature = "machine-host",
    feature = "timer-probe-host"
))]
pub(in crate::pump) unsafe fn read_pressure(out: &mut Status) {
    unsafe { locked(|state| *out = state.pressure) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_pressure_read_locked(out: &mut MaybeUninit<Status>) {
    unsafe {
        locked(|state| out.write(state.pressure));
    }
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
#[inline(never)]
#[unsafe(no_mangle)]
pub(crate) extern "C" fn coffee_data_plane_pressure_status(
    out: Option<&mut MaybeUninit<Status>>,
) -> bool {
    unsafe extern "C" {
        safe fn coffee_slot_clock() -> u64;
    }
    let Some(out) = out else { return false };
    let status = out.write(update(|state| state.pressure));
    status.refresh(coffee_slot_clock());
    true
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_pressure(status: &Status) {
    unsafe { locked(|s| s.pressure = *status) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_pump_link(value: &mut Link, seed: bool) {
    unsafe { with_link(|link| if seed { *link = *value } else { *value = *link }) }
}
