//! One boot-lifetime publication shared by telemetry, brew and storage.
//! The existing data-plane critical section protects every field. The
//! workspace and drivers see only commands and detached projections.
use crate::{
    brew::{observations::Observations, recipes::Recipes},
    pump::state::Owner,
    snapshots::{DataPlaneStatus, MachineSnapshot},
};
use core::cell::UnsafeCell;

#[cfg_attr(not(target_arch = "xtensa"), repr(C, align(8)))]
pub(crate) struct Machine {
    pub(crate) pump: Owner,
    pub(crate) status: DataPlaneStatus,
    pub(crate) snapshot: MachineSnapshot,
    pub(crate) readings: Observations,
    pub(crate) recipes: Recipes,
    // Legacy component traces can reset a whole fixed-size host fixture.
    // The device uses only the actual size of the Rust owner.
    #[cfg(not(target_arch = "xtensa"))]
    _tail: [u8; crate::brew::recipes::FIXTURE_BYTES - size_of::<Recipes>()],
}

struct Shared(UnsafeCell<Machine>);
// SAFETY: all five fields share one port lock. The pump guard and each
// already-locked adapter finish their loans before releasing that lock.
unsafe impl Sync for Shared {}
// SAFETY: only fixed-width scalars and arrays, apart from enums with a
// zero (idle/empty) variant. Boot supplies calibration and recipe defaults
// before publishing the queues. Reattachment does not reset this object.
static MACHINE: Shared = Shared(UnsafeCell::new(unsafe { core::mem::zeroed() }));

/// The caller already owns the data-plane lock and has no outstanding
/// machine loan. Never call a driver, wait or reenter while borrowed.
pub(crate) unsafe fn locked<T>(f: impl FnOnce(&mut Machine) -> T) -> T {
    f(unsafe { &mut *MACHINE.0.get() })
}

#[cfg(any(
    target_arch = "xtensa",
    feature = "pump-host",
    feature = "event-host",
    feature = "lifecycle-host"
))]
pub(crate) fn view(_guard: &crate::pump::state::Access) -> &Machine {
    // SAFETY: Access holds the data-plane lock. No mutable loan can
    // overlap this shared borrow of the guard.
    unsafe { &*MACHINE.0.get() }
}

#[cfg(any(target_arch = "xtensa", feature = "record-host", feature = "pump-host"))]
/// # Safety
/// Only the pump guard may expose disjoint mutable projections. Callers
/// already using a field-specific owner must go through its authority checks.
pub(crate) unsafe fn edit(_guard: &mut crate::pump::state::Access) -> &mut Machine {
    // SAFETY: Access has a private constructor. Its exclusive borrow
    // pins this loan to the lock and prevents any second projection.
    unsafe { &mut *MACHINE.0.get() }
}

// Single-threaded component traces may seed an initial condition or
// inspect the publication between operations. Never link these on device.
#[cfg(not(target_arch = "xtensa"))]
#[path = "../../tools/native_transport/machine_fixture.rs"]
mod fixture;
