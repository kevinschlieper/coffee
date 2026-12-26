//! Panel snapshots and updates share the data-plane lock. No mutable loan escapes.
use super::{
    Input,
    presentation::{self, Metrics},
};
use crate::snapshots::DataPlaneStatus as Status;
#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
use crate::snapshots::DisplayProfile;
use core::cell::UnsafeCell;
#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
use core::mem::MaybeUninit;

struct State(UnsafeCell<Metrics>);
// SAFETY: panel and client access is serialized by the same lock.
unsafe impl Sync for State {}
static STATE: State = State(UnsafeCell::new(Metrics::NEW));

#[cfg(all(
    feature = "screen-host",
    not(any(target_arch = "xtensa", feature = "machine-host"))
))]
unsafe extern "C" {
    #[link_name = "coffee_data_plane_started"]
    pub(super) safe fn started() -> bool;
}
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(super) use crate::boot_adapter::ready as started;

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_data_plane_display_profile(out: &mut MaybeUninit<DisplayProfile>) {
    // Copy directly into caller storage, without a profile-sized local.
    let now = clock();
    locked(|state| {
        out.write(state.profile).at_us = now;
    });
}

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_data_plane_display_ui_wake(
    expected: *const core::ffi::c_char,
    seconds: u8,
) -> bool {
    let now = clock();
    // SAFETY: the binding supplies a terminated copy. Identity and
    // startup readiness share the publication lock.
    let runtime = unsafe { crate::identity_adapter::bytes(&expected) };
    with_lock(|| unsafe {
        crate::identity_adapter::request_locked(runtime, seconds, now, started())
    })
}

pub(crate) unsafe fn panel_status_locked(out: &mut Status) {
    unsafe { &*STATE.0.get() }.snapshot(out);
    unsafe { super::rotation_adapter::status_locked(out) };
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_panel_status(out: &mut Status) {
    unsafe { panel_status_locked(out) };
}

pub(super) unsafe fn invalidate_locked() {
    unsafe { &mut (*STATE.0.get()).ui }.invalidate();
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_panel_invalidate() {
    unsafe { invalidate_locked() }
}

unsafe fn sample(ui: &presentation::Ui, input: &mut Input, now: u64) {
    // All three owners use the data-plane lock. Consume a wake exactly
    // once, even when layout acquisition must wait for another cycle.
    let wake = unsafe { crate::identity_adapter::take_locked() };
    let uart = unsafe { crate::inbox_adapter::activity_locked() };
    ui.inputs(input, now, uart, wake);
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_panel_inputs_locked(input: &mut Input, now: u64) {
    unsafe { sample(&(*STATE.0.get()).ui, input, now) }
}

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
pub(super) fn inputs(input: &mut Input) {
    locked(|state| unsafe { sample(&state.ui, input, clock()) });
}

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
pub(super) fn clock() -> u64 {
    unsafe extern "C" {
        safe fn coffee_slot_clock() -> u64;
    }
    coffee_slot_clock()
}

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
#[inline(always)]
pub(super) fn sample_sound(out: &mut super::sound::Audio) {
    // SAFETY: the same lock covers the machine, readings and live shot.
    // Copy only the input fields. Reading the clock and playing cues
    // both happen after releasing the lock.
    with_lock(|| unsafe {
        crate::machine_adapter::locked(|state| {
            out.snapshot(
                &state.snapshot,
                state.readings.sound(&state.status.shot_live),
            );
        })
    })
}

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
#[inline(always)]
pub(super) fn locked<T>(f: impl FnOnce(&mut Metrics) -> T) -> T {
    // Only borrow the metrics when a caller needs them. Rotation completion
    // invalidates the UI through its own short borrow under the same lock.
    with_lock(|| f(unsafe { &mut *STATE.0.get() }))
}

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
#[inline(always)]
pub(super) fn with_lock<T>(f: impl FnOnce() -> T) -> T {
    unsafe extern "C" {
        fn coffee_slot_lock(enter: bool);
    }
    // SAFETY: this is the same lock used by the panel and status readers.
    // Only bounded field updates run inside the critical section.
    unsafe { coffee_slot_lock(true) };
    let value = f();
    unsafe { coffee_slot_lock(false) };
    value
}

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
pub(super) fn storage(available: bool) {
    locked(|state| state.ui.storage(available));
}

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
pub(super) fn published(generation: u32, count: u16) {
    let now = clock();
    locked(|state| state.ui.publish(generation, count, now));
}

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
#[unsafe(no_mangle)]
#[inline(never)]
pub(crate) extern "C" fn coffee_data_plane_display_ui_error() {
    locked(|state| state.ui.error());
}
