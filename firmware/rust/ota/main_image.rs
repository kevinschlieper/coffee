//! The active partition, the installed layout and the bootloader state
//! are separate observations. Only the storage worker admits a transfer.
//! A missing state entry is meaningful for journal recovery but cannot
//! confirm a dual-slot image.
#![forbid(unsafe_code)]
use super::{
    record::{Id, MAX_IMAGE},
    update_adapter::slot::{self as io, Main},
};
use core::ffi::CStr;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Boot {
    Valid,
    Pending,
    Other,
    Untracked,
    Error,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ImageState {
    Valid,
    Pending,
    Other,
}

impl Main {
    fn installed() -> Option<(Self, u32)> {
        let running = Self::current()?;
        let (address, capacity) = io::main_slot()?;
        (running.address() == address).then_some((running, capacity))
    }
    pub(super) fn inspect() -> Result<(Self, ImageState), &'static CStr> {
        let (image, _) = Self::installed().ok_or(c"USB OTA POC confirmation requires ota_0")?;
        let state = match image.state() {
            Boot::Valid => ImageState::Valid,
            Boot::Pending => ImageState::Pending,
            Boot::Other => ImageState::Other,
            Boot::Untracked | Boot::Error => return Err(c"cannot inspect USB OTA POC boot state"),
        };
        Ok((image, state))
    }
    pub(super) fn running() -> Option<Self> {
        let (image, state) = Self::inspect().ok()?;
        (state == ImageState::Valid).then_some(image)
    }
    pub(super) fn confirmed(expected: &Id) -> Option<Self> {
        if io::identity() != Some(expected) {
            return None;
        }
        Self::running()
    }
    pub(super) fn layout() -> Option<Self> {
        let (image, capacity) = Self::installed()?;
        (capacity == MAX_IMAGE && image.capacity() == capacity && io::recovery_present())
            .then_some(image)
    }
    pub(super) fn verify(&self, out: &mut [u32; 96]) -> Option<u32> {
        let len = self.verified_size(out);
        (1..=self.capacity()).contains(&len).then_some(len)
    }
}
