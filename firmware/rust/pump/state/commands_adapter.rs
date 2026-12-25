//! Copy optional C strings before locking. No client buffer survives a call.
use super::{Access, Id, Learning, Settings, commands, commands::FlowWrite};
use crate::{
    id_adapter::shot_id,
    pump::{Model, learn::Fit},
    snapshots::{PumpStatus, Recipe},
};
use core::mem::MaybeUninit;

unsafe extern "C" {
    #[link_name = "coffee_slot_clock"]
    pub(super) safe fn clock() -> u64;
}

#[unsafe(no_mangle)]
extern "C" fn coffee_data_plane_selected_recipe(out: Option<&mut MaybeUninit<Recipe>>) -> bool {
    out.is_some_and(|out| commands::recipe(false, out))
}
#[unsafe(no_mangle)]
extern "C" fn coffee_data_plane_live_recipe(out: Option<&mut MaybeUninit<Recipe>>) -> bool {
    out.is_some_and(|out| commands::recipe(true, out))
}

#[unsafe(no_mangle)]
#[inline(never)]
extern "C" fn coffee_data_plane_pump_strength_status(
    out: Option<&mut MaybeUninit<PumpStatus>>,
) -> bool {
    let Some(out) = out else {
        return false;
    };
    Access::enter().pump_status(out);
    true
}

#[unsafe(no_mangle)]
extern "C" fn coffee_data_plane_pump_interface_select(mode: u8, generation: u32) -> bool {
    commands::select_interface(mode, generation)
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
#[inline(never)]
unsafe extern "C" fn coffee_data_plane_pump_strength_auto_stop_admit(
    id: *const u8,
    owner_id: u32,
    run_generation: u32,
    lifecycle_epoch: u32,
    admitted_us: u64,
) -> bool {
    unsafe { shot_id(id) }.is_some_and(|shot| {
        commands::admit(
            &shot,
            owner_id,
            run_generation,
            lifecycle_epoch,
            admitted_us,
        )
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_data_plane_preinfusion_stop_failed(id: *const u8, generation: u32) {
    if let Some(shot) = unsafe { shot_id(id) } {
        commands::failed(shot, generation);
    }
}

unsafe fn optional(ptr: *const u8) -> Option<Id> {
    if ptr.is_null() || unsafe { *ptr } == 0 {
        Some([0; 33])
    } else {
        unsafe { shot_id(ptr) }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_data_plane_pump_strength_override(
    percent: u32,
    id: *const u8,
    generation: u32,
) -> bool {
    unsafe { optional(id) }.is_some_and(|shot| commands::manual(shot, generation, Some(percent)))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_data_plane_pump_strength_reset(id: *const u8, generation: u32) -> bool {
    unsafe { optional(id) }.is_some_and(|shot| commands::manual(shot, generation, None))
}

#[unsafe(no_mangle)]
extern "C" fn coffee_pump_flow_configure(
    settings: Option<&Settings>,
    model: Option<&Model>,
    learning: Option<&Learning>,
    expected: u32,
) -> FlowWrite {
    settings.map_or(FlowWrite::InvalidSettings, |s| {
        commands::configure(s, model, learning, expected)
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_data_plane_pump_flow_shot_fit(
    id: *const u8,
    revision: u32,
    fit: Option<&mut MaybeUninit<Fit>>,
) -> bool {
    let (Some(shot), Some(fit)) = (unsafe { shot_id(id) }, fit) else {
        return false;
    };
    commands::fit(&shot, revision, fit)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_pump_flow_commit(
    id: *const u8,
    revision: u32,
    learning: Option<&Learning>,
) -> FlowWrite {
    let Some(learning) = learning else {
        return FlowWrite::InvalidLearning;
    };
    let Some(shot) = (unsafe { shot_id(id) }) else {
        return FlowWrite::Rejected;
    };
    commands::learn(&shot, revision, learning)
}

#[unsafe(no_mangle)]
extern "C" fn coffee_data_plane_steam_water_ready() -> bool {
    commands::steam_ready()
}
