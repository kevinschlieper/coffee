//! Only recovery boot can acquire the SDK's immutable main partition
//! descriptor. Keep it together with its capacity across the transaction.
//! The token is task-local and is never published to another recovery.
use core::{ffi::c_void, ptr::NonNull};
type Handle = NonNull<c_void>;

pub(super) struct Main {
    partition: Handle,
    capacity: u32,
}

unsafe extern "C" {
    #[cfg(any(target_arch = "xtensa", feature = "boot-host"))]
    fn coffee_boot_partition(
        recovery: bool,
        address: &mut u32,
        capacity: &mut u32,
    ) -> Option<Handle>;
    fn coffee_recover_select(partition: Handle) -> bool;
}

#[cfg(any(target_arch = "xtensa", feature = "boot-host"))]
fn slot(recovery: bool) -> Option<(Handle, core::ops::Range<u32>)> {
    let (mut address, mut capacity) = (0, 0);
    // SAFETY: the SDK descriptor is immutable throughout this boot.
    let partition = unsafe { coffee_boot_partition(recovery, &mut address, &mut capacity) }?;
    let end = address.checked_add(capacity)?;
    (end > address).then_some((partition, address..end))
}

#[cfg(any(target_arch = "xtensa", feature = "boot-host"))]
pub(super) fn recovery_region() -> Option<core::ops::Range<u32>> {
    slot(true).map(|(_, region)| region)
}

impl Main {
    #[cfg(any(target_arch = "xtensa", feature = "boot-host"))]
    pub(super) fn find(
        _boot: super::recovery_adapter::Boot,
        recovery: core::ops::Range<u32>,
    ) -> Option<Self> {
        let (partition, main) = slot(false)?;
        // A bad table must never grant a writer for running recovery code.
        if main.start < recovery.end && recovery.start < main.end {
            return None;
        }
        Some(Self {
            partition,
            capacity: main.end - main.start,
        })
    }

    #[cfg(not(target_arch = "xtensa"))]
    pub(super) unsafe fn fixture(partition: Handle, capacity: u32) -> Self {
        Self {
            partition,
            capacity,
        }
    }

    pub(super) fn select(&mut self) -> bool {
        unsafe { coffee_recover_select(self.partition) }
    }
}

#[cfg(any(target_arch = "xtensa", feature = "recovery-host"))]
mod usb {
    use super::*;
    unsafe extern "C" {
        fn coffee_recover_erase(partition: Handle, bytes: u32) -> bool;
        fn coffee_recover_write(
            partition: Handle,
            offset: u32,
            bytes: *const u8,
            size: u32,
        ) -> bool;
    }
    impl Main {
        pub(in crate::ota) fn capacity(&self) -> u32 {
            self.capacity
        }
        pub(in crate::ota) fn erase(&mut self, bytes: u32) -> bool {
            bytes <= self.capacity && unsafe { coffee_recover_erase(self.partition, bytes) }
        }
        pub(in crate::ota) fn write(&mut self, offset: u32, bytes: &[u8]) -> bool {
            if bytes.is_empty() || bytes.len() > self.capacity.saturating_sub(offset) as usize {
                return false;
            }
            unsafe {
                coffee_recover_write(self.partition, offset, bytes.as_ptr(), bytes.len() as u32)
            }
        }
    }
}

#[cfg(any(target_arch = "xtensa", feature = "sd-host"))]
pub(super) mod sd {
    use super::*;
    use crate::ota::sd::Block;
    use core::mem::ManuallyDrop;

    unsafe extern "C" {
        fn coffee_sd_state(partition: Handle) -> i32;
        fn coffee_sd_verified_size(partition: Handle) -> u32;
        fn coffee_sd_read(partition: Handle, offset: u32, bytes: *mut u8, len: u32) -> bool;
        fn coffee_sd_begin(partition: Handle, size: u32, handle: &mut u32) -> bool;
        fn coffee_sd_write(handle: u32, bytes: *const u8, len: u32) -> bool;
        fn coffee_sd_abort(handle: u32);
        fn coffee_sd_end(handle: u32) -> bool;
    }
    impl Main {
        pub(in crate::ota) fn state(&self) -> i32 {
            unsafe { coffee_sd_state(self.partition) }
        }
        pub(in crate::ota) fn verified_size(&self) -> u32 {
            unsafe { coffee_sd_verified_size(self.partition) }
        }
        pub(in crate::ota) fn read<'b>(
            &self,
            offset: u32,
            remaining: u32,
            block: &'b mut Block,
        ) -> Option<&'b [u8]> {
            let count = remaining.min(block.len() as u32);
            let dst = block.as_mut_ptr().cast();
            if count == 0
                || count > self.capacity.saturating_sub(offset)
                || !unsafe { coffee_sd_read(self.partition, offset, dst, count) }
            {
                return None;
            }
            // SAFETY: a successful read initializes exactly count bytes.
            Some(unsafe { core::slice::from_raw_parts(dst, count as usize) })
        }
        pub(in crate::ota) fn begin(&mut self, size: u32) -> Option<Writer<'_>> {
            let mut handle = 0;
            if size > self.capacity
                || !unsafe { coffee_sd_begin(self.partition, size, &mut handle) }
            {
                return None;
            }
            Some(Writer {
                handle,
                _main: self,
            })
        }
    }

    // A partition cannot be selected, inspected or rewritten during an
    // SDK OTA transfer. Completion consumes the handle even on failure.
    pub(in crate::ota) struct Writer<'a> {
        handle: u32,
        _main: &'a mut Main,
    }
    impl Writer<'_> {
        pub(in crate::ota) fn write(&mut self, bytes: &[u8]) -> bool {
            unsafe { coffee_sd_write(self.handle, bytes.as_ptr(), bytes.len() as u32) }
        }
        pub(in crate::ota) fn end(self) -> bool {
            let writer = ManuallyDrop::new(self);
            unsafe { coffee_sd_end(writer.handle) }
        }
    }
    impl Drop for Writer<'_> {
        fn drop(&mut self) {
            unsafe { coffee_sd_abort(self.handle) }
        }
    }
}
