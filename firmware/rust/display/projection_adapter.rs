//! Synchronous loans from the display task. The context is a fully
//! initialized frame with a tagged page supplied by the UI binding.
use super::observe;
use crate::snapshots::{
    DisplayProjection, DisplayTransition, Frame, PlanPage, StageLabels, Statistics,
};
use core::{ffi::c_void, ptr::NonNull};

#[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
use crate::snapshots::{MachineSnapshot, Snapshot};
use crate::snapshots::{PressureStatus, PumpStatus};

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
use crate::scale::coffee_ble_output_stop_snapshot;

#[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
unsafe extern "C" {
    safe fn coffee_data_plane_snapshot(out: Option<&mut MachineSnapshot>) -> bool;
    #[link_name = "coffee_data_plane_brew_runtime_snapshot"]
    safe fn brew_runtime_snapshot(out: &mut Snapshot) -> bool;
}
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
use crate::brew::copy_status;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
use crate::brew::read::{brew_runtime_snapshot, coffee_data_plane_snapshot};

unsafe extern "C" {
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    #[link_name = "coffee_brew_runtime_status"]
    safe fn copy_status(out: &mut crate::snapshots::Status);
    safe fn coffee_data_plane_pump_strength_status(out: &mut PumpStatus) -> bool;
    safe fn coffee_data_plane_pressure_status(out: &mut PressureStatus) -> bool;
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    safe fn coffee_ble_output_stop_snapshot(out: &mut crate::snapshots::Scale) -> bool;
    safe fn coffee_display_wall() -> i64;
    fn coffee_display_wifi(network: *mut core::ffi::c_void) -> bool;
}

// The panel lends independent projection and network buffers. The latter is
// the driver's opaque wifi_ap_record_t, borrowed only for the Wi-Fi query.
#[inline(never)]
pub(super) unsafe fn refresh(state: &mut DisplayProjection, network: NonNull<c_void>) {
    // Each producer fills the existing detached PSRAM slot under its own
    // synchronization. Never nest those reads under the recipe lock.
    coffee_data_plane_snapshot(Some(&mut state.machine));
    brew_runtime_snapshot(&mut state.input);
    copy_status(&mut state.brew);
    coffee_data_plane_pump_strength_status(&mut state.pump);
    coffee_data_plane_pressure_status(&mut state.pressure);
    coffee_ble_output_stop_snapshot(&mut state.scale);
    let mut turn = DisplayTransition::EMPTY;
    read_context(state, &mut turn);
    observe::refresh(
        state,
        &mut turn,
        super::presentation_adapter::clock(),
        || coffee_display_wall(),
        || unsafe { coffee_display_wifi(network.as_ptr()) },
    );
}

// Finish the bounded recipe and context copy before entering the deeper
// drawing projection. Their stack frames must not overlap on the panel task.
#[inline(never)]
fn read_context(state: &mut DisplayProjection, turn: &mut DisplayTransition) {
    super::presentation_adapter::locked(|_| {
        // SAFETY: presentation holds the publication lock. No machine
        // reference survives projection into the display's own frame.
        unsafe {
            (&*STATE.0.get()).context(&mut state.context);
            crate::machine_adapter::locked(|m| {
                m.recipes
                    .display(m.status.shot_live.start_monotonic_us, state, turn);
            });
        }
    });
}

pub(super) fn publish(model: &Model) {
    super::presentation_adapter::locked(|_| unsafe { (&mut *STATE.0.get()).publish(model) });
}

// Only borrow the member written by projection for this output view.
// Standby uses the zero-initialized statistics slot until a cache arrives.
// This is distinct from the workspace context, where BREW carries labels.
pub(super) enum Output<'a> {
    Brew(&'a crate::snapshots::Goal),
    Plan(&'a PlanPage),
    Statistics(&'a Statistics),
    Other,
}

pub(super) fn output(frame: &Frame) -> Output<'_> {
    use super::model::{BREW, PLAN, STANDBY, STATISTICS};
    unsafe {
        match frame.view {
            BREW => Output::Brew(&frame.page.goal),
            PLAN => Output::Plan(&frame.page.plan),
            STATISTICS | STANDBY => Output::Statistics(&frame.page.statistics),
            _ => Output::Other,
        }
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_display_unchanged(state: &DisplayProjection) -> bool {
    state.unchanged()
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_display_remember(state: &mut DisplayProjection) {
    state.remember();
}

pub(super) enum Page<'a> {
    Labels(&'a StageLabels),
    Plan(&'a PlanPage),
    Statistics(&'a Statistics),
    Other,
}

pub(super) fn page(context: &Frame) -> Page<'_> {
    use super::model::{BREW, PLAN, READY, STATISTICS};
    // SAFETY: the binding zeroes the frame before populating the member
    // for the selected view. READY may carry the idle statistics cache.
    unsafe {
        match context.view {
            BREW => Page::Labels(&context.page.stage_labels),
            PLAN => Page::Plan(&context.page.plan),
            STATISTICS | READY => Page::Statistics(&context.page.statistics),
            _ => Page::Other,
        }
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_display_brew_goal(
    frame: &mut Frame,
    recipe: &crate::snapshots::Recipe,
    request: &crate::snapshots::Request,
    loading: &crate::snapshots::Loading,
    stage: Option<&crate::brew::profile::Stage>,
    counted: u16,
) {
    super::goal::brew(frame, recipe, request, loading, stage, counted);
}

use super::projection::Publication;
use crate::snapshots::Model;
use core::{cell::UnsafeCell, mem::MaybeUninit};

struct State(UnsafeCell<Publication>);
// SAFETY: all publication and context loans end under the same lock.
// Only detached copies cross the workspace boundary.
unsafe impl Sync for State {}
static STATE: State = State(UnsafeCell::new(Publication::EMPTY));

#[unsafe(no_mangle)]
extern "C" fn coffee_data_plane_display_context(
    context: &mut Frame,
    timeline: &crate::snapshots::DisplayTimeline,
) {
    context.timeline(timeline);
    super::presentation_adapter::with_lock(|| unsafe {
        (&mut *STATE.0.get()).set_context(context)
    });
}

#[unsafe(no_mangle)]
extern "C" fn coffee_data_plane_display_model(out: Option<&mut MaybeUninit<Model>>) -> bool {
    let Some(out) = out else {
        return false;
    };
    super::presentation_adapter::with_lock(|| {
        let Some(model) = (unsafe { &*STATE.0.get() }).read() else {
            return false;
        };
        out.write(*model);
        true
    })
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_display_refresh(
    state: &mut DisplayProjection,
    network: NonNull<c_void>,
) {
    unsafe { refresh(state, network) }
}
