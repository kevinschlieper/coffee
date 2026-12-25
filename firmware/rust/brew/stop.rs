//! A workspace gets authority over one run. Publish the epoch before
//! releasing the lock so a concurrent stop cannot be hidden by an older
//! begin. The wake and the timestamp read both run outside the guard.
#![forbid(unsafe_code)]
use super::observation_adapter::EPOCH;
use crate::{pump::state::Access, snapshots::StopInput};
use core::sync::atomic::Ordering;

#[inline(never)]
pub(crate) fn begin(generation: u32, at: u64, cutoff: u32) {
    if generation == 0 || at == 0 {
        return;
    }
    {
        let mut machine = Access::enter();
        let epoch = machine.readings().cache.begin(generation, at, cutoff);
        EPOCH.store(epoch, Ordering::Release);
    }
    crate::wake_adapter::control();
}

#[derive(Clone, Copy)]
pub(crate) enum Boundary {
    Workspace,
    Transport,
}

#[inline(never)]
pub(crate) fn invalidate(generation: u32, boundary: Boundary) {
    {
        let mut machine = Access::enter();
        let epoch = machine
            .readings()
            .cache
            .invalidate(generation, matches!(boundary, Boundary::Transport));
        if epoch == 0 {
            return;
        }
        EPOCH.store(epoch, Ordering::Release);
    }
    crate::wake_adapter::control();
}

#[inline(never)]
pub(crate) fn read(generation: u32, out: &mut StopInput) -> bool {
    if generation == 0 {
        return false;
    }
    {
        let mut machine = Access::enter();
        let Some(row) = machine.readings().cache.read(generation) else {
            return false;
        };
        *out = *row;
    }
    out.read_us = crate::client_adapter::workspace::clock();
    out.read_us != 0
}
