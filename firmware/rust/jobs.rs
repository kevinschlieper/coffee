//! Target updates and job receipts publish under one data-plane lock.
//! Read-only observation witnesses only need the target projection.
#![forbid(unsafe_code)]

mod targets;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) use targets::restore as restore_target;
#[cfg(any(target_arch = "xtensa", feature = "jobs-host", feature = "queue-host"))]
mod receipts;
#[cfg(any(target_arch = "xtensa", feature = "jobs-host"))]
pub(crate) use receipts::deliver;

pub(super) struct Jobs {
    pub(super) targets: targets::Targets,
    #[cfg(any(target_arch = "xtensa", feature = "jobs-host", feature = "queue-host"))]
    receipts: receipts::Receipts,
}

impl Jobs {
    pub(super) const EMPTY: Self = Self {
        targets: targets::Targets::DEFAULT,
        #[cfg(any(target_arch = "xtensa", feature = "jobs-host", feature = "queue-host"))]
        receipts: receipts::Receipts::EMPTY,
    };
}
