//! Frame admission, sleep schedules and presentation receipts.
mod admit;
mod admit_adapter;
mod bindings;
pub(crate) mod calendar;
mod canvas;
mod canvas_adapter;
#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
mod capture;
#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
mod capture_adapter;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) use capture_adapter::{install as install_capture, reset as reset_capture};
#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
mod compose_adapter;
#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
mod goal;
mod graph;
mod handoff;
pub(crate) use handoff::ready as panel_ready;
#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
mod mailbox;
#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
mod mailbox_adapter;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) use mailbox_adapter::{install as install_ui, open as open_layout};
mod model;
mod model_adapter;
mod number;
#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
mod observe;
// Reduced host builds expose status readers without linking the worker.
#[cfg_attr(
    not(any(target_arch = "xtensa", feature = "screen-host")),
    allow(dead_code)
)]
mod presentation;
mod presentation_adapter;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) use presentation_adapter::{
    coffee_data_plane_display_ui_error as ui_error, panel_status_locked,
};
#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
mod projection;
#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
mod projection_adapter;
pub(crate) use number::json_real;
mod render;
mod rotation;
#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
pub(crate) use rotation_adapter::rotation_machine_locked;
mod rotation_adapter;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) use rotation_adapter::{overwritten_locked, reset_touch_locked};
mod settings;
mod signature;
#[cfg(any(test, target_arch = "xtensa", feature = "screen-host"))]
mod sound;
mod text;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) use rotation_adapter::install_touch;
#[cfg(any(test, target_arch = "xtensa", feature = "screen-host"))]
mod timing;
#[cfg_attr(
    not(any(target_arch = "xtensa", feature = "screen-host")),
    allow(dead_code)
)]
mod touch;
#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
mod touch_adapter;
#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
mod worker;
#[allow(dead_code)]
mod field {
    include!(concat!(env!("OUT_DIR"), "/display_fields.rs"));
}

#[unsafe(no_mangle)]
extern "C" fn coffee_data_plane_sound_settings_set(volume: i32, muted: bool) -> bool {
    settings::set_sound(volume, muted)
}

#[unsafe(no_mangle)]
extern "C" fn coffee_data_plane_display_sleep_settings_set(
    enabled: i32,
    scheduled: i32,
    start: i32,
    end: i32,
) -> bool {
    settings::set_sleep(enabled, scheduled, start, end)
}

struct SleepSettings {
    enabled: bool,
    scheduled: bool,
    start: u16,
    end: u16,
}

#[repr(C)]
#[derive(Default)]
pub struct Input {
    now: u64,
    uart: u64,
    requested_until: u64,
    generation: u32,
    idle_ms: u32,
    button: bool,
    overlay: bool,
    awake: bool,
    stale: bool,
}
