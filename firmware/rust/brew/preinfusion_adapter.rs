//! Initialize the native slot in place, including the host ABI padding.
use super::preinfusion::Controller;
use core::mem::MaybeUninit;

impl Controller {
    pub(super) fn init(out: &mut MaybeUninit<Self>) -> &mut Self {
        // SAFETY: all fields are numeric. Zero denotes the inactive phase.
        unsafe {
            out.as_mut_ptr().write_bytes(0, 1);
            out.assume_init_mut()
        }
    }
}

#[cfg(not(target_arch = "xtensa"))]
mod host {
    use super::*;
    use crate::brew::profile::Exit;
    #[unsafe(no_mangle)]
    pub extern "C" fn coffee_preinfusion_init(out: Option<&mut MaybeUninit<Controller>>) {
        if let Some(out) = out {
            Controller::init(out);
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn coffee_preinfusion_begin(
        out: Option<&mut MaybeUninit<Controller>>,
        enabled: bool,
        percent: u8,
        pressure: u16,
        bloom: f32,
        start: u64,
        pressurized: f32,
        abort: &Exit,
    ) -> bool {
        let Some(out) = out else { return false };
        Controller::begin(
            out,
            enabled,
            percent,
            pressure,
            bloom,
            start,
            pressurized,
            abort.value,
        )
        .is_some()
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn coffee_preinfusion_fail(
        controller: Option<&mut Controller>,
        reason: u8,
    ) -> bool {
        controller.is_some_and(|c| c.fail(reason))
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn coffee_preinfusion_stop_request_failed(controller: Option<&mut Controller>) {
        if let Some(c) = controller {
            c.stop_request_failed();
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn coffee_preinfusion_observe(
        controller: Option<&mut Controller>,
        active: bool,
        now: u64,
        valid: bool,
        fresh: bool,
        pressure: i32,
        bloom: f32,
        pressurized: f32,
    ) -> bool {
        controller
            .is_some_and(|c| c.observe(active, now, valid, fresh, pressure, bloom, pressurized))
    }
}
