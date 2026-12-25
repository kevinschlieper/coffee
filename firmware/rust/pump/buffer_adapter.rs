//! Reset the numeric PSRAM slots in place, including the learner's
//! history rings. Never construct another learner on the brew task stack.
use super::{controller::Controller, learn::Learner, state::decision::Result};

// SAFETY: all three slots contain only numbers, byte flags and arrays
// of the same. Their owners restore the nonzero defaults after reset.
// Keep the set closed. Other objects may contain non-null handles.
macro_rules! clear_slot {
    ($($slot:ty),+) => {$(
        impl $slot {
            pub(super) fn clear_storage(&mut self) {
                unsafe { core::ptr::write_bytes(self, 0, 1) }
            }
        }
    )+};
}
clear_slot!(Controller, Learner, Result);
