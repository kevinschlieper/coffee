//! Sample the phase under the data-plane lock and release it before
//! signaling or blocking on the semaphore.
#[cfg(any(target_arch = "xtensa", feature = "wake-host"))]
mod native {
    use crate::wake;
    use core::{
        ffi::c_void,
        ptr::{NonNull, null_mut},
        sync::atomic::{AtomicPtr, Ordering},
    };

    type Handle = NonNull<c_void>;
    static OWNER: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

    // SAFETY: only the serialized boot owner may initialize the static
    // semaphore. A later startup retry reuses the already published gate.
    #[cfg_attr(
        not(target_arch = "xtensa"),
        unsafe(export_name = "coffee_test_wake_start")
    )]
    pub(crate) unsafe extern "C" fn start() -> bool {
        if Latch::get().is_some() {
            return true;
        }
        let Some(handle) = (unsafe { coffee_wake_create() }) else {
            return false;
        };
        OWNER.store(handle.as_ptr(), Ordering::Release);
        true
    }

    pub(crate) struct Latch(Handle);
    impl Latch {
        pub(crate) fn get() -> Option<Self> {
            Handle::new(OWNER.load(Ordering::Acquire)).map(Self)
        }
        pub(crate) fn give(self) {
            // SAFETY: a published handle remains live through reboot.
            unsafe { coffee_wake_give(self.0) }
        }
        pub(crate) fn take(self, timeout_ms: i32) {
            unsafe { coffee_wake_take(self.0, timeout_ms) }
        }
    }

    unsafe extern "C" {
        fn coffee_wake_create() -> Option<Handle>;
        #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
        pub(crate) safe fn coffee_wake_phase() -> u8;
        fn coffee_wake_give(handle: Handle);
        fn coffee_wake_take(handle: Handle, timeout_ms: i32);
    }

    #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
    #[inline(never)]
    pub(crate) fn coffee_wake_phase() -> u8 {
        crate::pump::state::Access::enter()
            .view()
            .status
            .shot_live
            .phase
    }

    #[inline(never)]
    #[unsafe(export_name = "coffee_data_plane_control_owner_wake")]
    pub(crate) extern "C" fn control() {
        wake::control();
    }

    pub(crate) use wake::{scale, ui};

    #[cfg(not(target_arch = "xtensa"))]
    #[unsafe(no_mangle)]
    extern "C" fn coffee_data_plane_control_owner_wake_ui() {
        ui();
    }

    #[cfg(not(target_arch = "xtensa"))]
    #[unsafe(no_mangle)]
    extern "C" fn coffee_data_plane_control_owner_wake_for_scale() {
        scale();
    }

    #[unsafe(no_mangle)]
    extern "C" fn coffee_data_plane_control_owner_wait(timeout_ms: i32) -> u32 {
        wake::wait(timeout_ms)
    }
}

#[cfg(any(target_arch = "xtensa", feature = "wake-host"))]
pub(crate) use native::*;

// Isolated producer tests supply their own notification sink.
#[cfg(not(any(target_arch = "xtensa", feature = "wake-host")))]
unsafe extern "C" {
    #[cfg(any(
        feature = "brew-host",
        feature = "lifecycle-host",
        feature = "machine-events-host"
    ))]
    #[link_name = "coffee_data_plane_control_owner_wake"]
    pub(crate) safe fn control();
    #[cfg(any(feature = "delivery-host", feature = "screen-host"))]
    #[link_name = "coffee_data_plane_control_owner_wake_ui"]
    pub(crate) safe fn ui();
    #[cfg(feature = "sensor-host")]
    #[link_name = "coffee_data_plane_control_owner_wake_for_scale"]
    pub(crate) safe fn scale();
}
