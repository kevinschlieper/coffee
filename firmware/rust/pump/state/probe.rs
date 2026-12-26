//! Host probes exercise one phase of an isolated pump. Production commands
//! use the shared publication lock and the live owner's generation checks.
use super::receipts::{Change, Readback, Target};
use super::{Learning, Settings, State};
use crate::{
    id_adapter::{optional_shot_id, shot_id},
    snapshots::PumpRecipe,
};
use core::mem::MaybeUninit;

#[cfg(feature = "machine-host")]
#[unsafe(no_mangle)]
extern "C" fn coffee_recipes_select(
    recipe: &crate::snapshots::Recipe,
    program: &crate::brew::profile::Program,
) {
    super::select_recipe(recipe, program)
}

#[unsafe(no_mangle)]
extern "C" fn coffee_pump_initialize(out: &mut MaybeUninit<State>) {
    // All fields are fixed arrays and numbers. Initialize directly in
    // the publication slot, never a stack-sized copy of the controller.
    let s = unsafe {
        out.as_mut_ptr().write_bytes(0, 1);
        out.assume_init_mut()
    };
    s.initialize();
}

#[unsafe(no_mangle)]
extern "C" fn coffee_pump_strength_interface_request(
    s: Option<&mut State>,
    mode: u8,
    idle: u32,
) -> bool {
    s.is_some_and(|s| s.request(mode, idle))
}

#[unsafe(no_mangle)]
extern "C" fn coffee_pump_strength_interface_preempt_for_shot(s: Option<&mut State>) {
    if let Some(s) = s {
        s.preempt();
    }
}

#[unsafe(no_mangle)]
extern "C" fn coffee_pump_strength_brew_flush_set(s: Option<&mut State>, active: bool) -> bool {
    s.is_some_and(|s| s.flush(active))
}

#[unsafe(no_mangle)]
extern "C" fn coffee_pump_strength_update_steam_mode(s: Option<&mut State>, active: bool) -> bool {
    s.is_some_and(|s| s.steam(active))
}

// IDs and settings may refer to fields of the state under test. Copy the
// input before borrowing the state exclusively. IDs end at the first NUL.
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_pump_strength_select_recipe(
    s: *mut State,
    recipe: *const u8,
    revision: u32,
    percent: u32,
) -> bool {
    let Some(id) = (unsafe { shot_id(recipe) }) else {
        return false;
    };
    unsafe { s.as_mut() }.is_some_and(|s| s.select_recipe(&id, revision, percent))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_pump_strength_begin_shot(
    s: *mut State,
    shot: *const u8,
    recipe: *const u8,
    revision: u32,
    percent: u32,
    grams: f32,
    seconds: f32,
    pre: bool,
    start: u8,
    threshold: u16,
    bloom: f32,
    at: u64,
    pressurized: f32,
) -> bool {
    let (Some(shot), Some(id), Ok(percent)) = (
        unsafe { shot_id(shot) },
        unsafe { shot_id(recipe) },
        u8::try_from(percent),
    ) else {
        return false;
    };
    let recipe = PumpRecipe {
        valid: 1,
        recipe_id: id,
        shot_id: shot,
        recipe_revision: revision,
        pump_strength_percent: percent,
        target_output_g: grams,
        target_time_s: seconds,
        preinfusion_enabled: pre.into(),
        preinfusion_start_percent: start,
        preinfusion_target_pressure_mbar: threshold,
        bloom_duration_s: bloom,
        pressurized_bloom_duration_s: pressurized,
        ..PumpRecipe::EMPTY
    };
    unsafe { s.as_mut() }.is_some_and(|s| s.begin(&shot, &recipe, at))
}

#[unsafe(no_mangle)]
extern "C" fn coffee_pump_strength_preinfusion_observe(
    s: Option<&mut State>,
    at: u64,
    valid: bool,
    fresh: bool,
    pressure: i32,
    bloom: f32,
    pressurized: f32,
) -> bool {
    s.is_some_and(|s| s.bloom(at, valid, fresh, pressure, bloom, pressurized))
}

#[unsafe(no_mangle)]
extern "C" fn coffee_pump_strength_preinfusion_set_drive(
    s: Option<&mut State>,
    percent: u32,
) -> bool {
    s.is_some_and(|s| s.bloom_drive(percent))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_pump_strength_override(
    s: *mut State,
    percent: u32,
    shot: *const u8,
    generation: u32,
) -> bool {
    let Some(id) = (unsafe { optional_shot_id(shot) }) else {
        return false;
    };
    unsafe { s.as_mut() }.is_some_and(|s| s.manual(&id, generation, percent))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_pump_strength_reset(
    s: *mut State,
    shot: *const u8,
    generation: u32,
    at: u64,
) -> bool {
    let Some(id) = (unsafe { optional_shot_id(shot) }) else {
        return false;
    };
    unsafe { s.as_mut() }.is_some_and(|s| s.reset(&id, generation, at))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_pump_strength_end_shot(
    s: *mut State,
    shot: *const u8,
    percent: u32,
) -> bool {
    let Some(id) = (unsafe { optional_shot_id(shot) }) else {
        return false;
    };
    unsafe { s.as_mut() }.is_some_and(|s| s.end(&id, percent))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_pump_strength_flow_configure_settings(
    s: *mut State,
    settings: *const Settings,
    revision: u32,
) -> bool {
    let Some(input) = unsafe { settings.as_ref() }.copied() else {
        return false;
    };
    unsafe { s.as_mut() }.is_some_and(|s| s.configure(&input, revision))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_pump_strength_flow_learning_promote(
    s: *mut State,
    shot: *const u8,
    revision: u32,
    expected_shot: u32,
    learning: *const Learning,
) -> bool {
    let (Some(id), Some(input)) = (
        unsafe { optional_shot_id(shot) },
        unsafe { learning.as_ref() }.copied(),
    ) else {
        return false;
    };
    unsafe { s.as_mut() }.is_some_and(|s| s.promote(&id, revision, expected_shot, &input))
}

#[unsafe(no_mangle)]
extern "C" fn coffee_test_pump_worker(s: &mut State, ready: bool, error: &[u8; 32]) {
    s.worker(ready, error);
}

#[unsafe(no_mangle)]
extern "C" fn coffee_test_pump_error(s: &mut State, error: &[u8; 32]) {
    super::link::copy(&mut s.error, error);
}

#[unsafe(no_mangle)]
extern "C" fn coffee_test_pump_calibration(
    s: &mut State,
    state: u8,
    frequency_valid: bool,
    frequency: u8,
    level_valid: bool,
    level: u8,
    error: &[u8; 32],
) {
    s.calibration(
        state,
        &Readback {
            frequency: frequency_valid.then_some(frequency),
            level: level_valid.then_some(level),
        },
        error,
    )
}

#[unsafe(no_mangle)]
extern "C" fn coffee_pump_strength_target_snapshot(
    s: Option<&State>,
    percent: Option<&mut MaybeUninit<u8>>,
    active: Option<&mut MaybeUninit<bool>>,
    shot: Option<&mut MaybeUninit<[u8; 33]>>,
) -> bool {
    let (Some(s), Some(percent), Some(active), Some(shot)) = (s, percent, active, shot) else {
        return false;
    };
    let mut target = Target::EMPTY;
    if !s.target(&mut target) {
        return false;
    }
    percent.write(target.receipt.percent);
    active.write(target.active);
    shot.write(target.shot_id);
    true
}

#[unsafe(no_mangle)]
extern "C" fn coffee_test_pump_failed(s: &mut State) {
    s.set_failed();
}

#[unsafe(no_mangle)]
extern "C" fn coffee_pump_strength_record_set_ack(s: Option<&mut State>, percent: u32) -> bool {
    let (Some(s), Ok(percent)) = (s, u8::try_from(percent)) else {
        return false;
    };
    s.acknowledge(percent)
}

#[unsafe(no_mangle)]
extern "C" fn coffee_pump_strength_interface_take(
    s: Option<&mut State>,
    mode: Option<&mut MaybeUninit<u8>>,
) -> i32 {
    let (Some(s), Some(out)) = (s, mode) else {
        return 0;
    };
    match s.take() {
        Some(Change::Cancelled) => -1,
        Some(Change::Select(mode)) => {
            out.write(mode);
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
extern "C" fn coffee_pump_strength_interface_finish(s: Option<&mut State>) {
    if let Some(s) = s {
        s.finish(None);
    }
}
