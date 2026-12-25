//! One tare state for both radio command receipts and sample verification.
use super::super::lifecycle_adapter::borrowed;
#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
use super::Tare;
#[cfg(not(target_arch = "xtensa"))]
use super::{Input, MaybeUninit, View};

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_tare_step(
    op: u8,
    input: Option<&Input>,
    out: Option<&mut MaybeUninit<View>>,
) -> bool {
    // SAFETY: callers already hold owner_mux across queue admission or
    // a single receipt. step performs no driver operations or callbacks.
    unsafe { borrowed(|radio| super::step(&mut radio.tare, op, input, out)) }
}

#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
pub(in crate::scale) fn observe<T>(f: impl FnOnce(&mut Tare, i32) -> T) -> T {
    unsafe extern "C" {
        fn coffee_scale_tare_enter() -> i32;
        fn coffee_scale_leave();
    }
    // SAFETY: no borrow escapes this critical section. The caller only
    // advances verification and copies the detached view while locked.
    unsafe {
        let timeout = coffee_scale_tare_enter();
        let value = borrowed(|radio| f(&mut radio.tare, timeout));
        coffee_scale_leave();
        value
    }
}
