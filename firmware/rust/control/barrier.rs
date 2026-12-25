//! A reservation holds one reference on each requested UART direction.
//! The queue and in-flight counts remain free to change between ticks.
#![forbid(unsafe_code)]
use crate::transport::receipt_adapter as commands;

pub(crate) fn reserve(mask: u8) -> bool {
    commands::claim(mask, true)
}
pub(crate) fn finish(mask: u8) -> bool {
    commands::claim(mask, false)
}

pub(crate) fn settle(mask: u8) -> bool {
    for _ in 0..800 {
        if commands::settled(mask) {
            return true;
        }
        super::signal_adapter::wait_tick();
    }
    false
}
