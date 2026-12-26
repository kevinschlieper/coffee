//! Read the release partition before the VM mounts it. A complete, immutable
//! profile is published once. Neither a retry nor a soft reset can change it.
use super::{UartConfig, profile};
use core::mem::MaybeUninit;

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_validate_uart_pair(
    ports: Option<&[UartConfig; 2]>,
    allowed: u64,
    minimum: u32,
    maximum: u32,
) -> bool {
    ports.is_some_and(|p| profile::valid_pair(p, allowed, minimum, maximum))
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_machine_profile_decode(
    bytes: *const u8,
    size: usize,
    out: Option<&mut MaybeUninit<[UartConfig; 2]>>,
) -> bool {
    let Some(out) = out else { return false };
    if bytes.is_null() || size > profile::MAX_BYTES {
        return false;
    }
    // SAFETY: the flash owner supplies the exact initialized file length.
    let bytes = unsafe { core::slice::from_raw_parts(bytes, size) };
    let Some(ports) = profile::decode(bytes) else {
        return false;
    };
    out.write(ports);
    true
}

#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
pub(crate) mod hardware {
    use super::*;
    use crate::client::Id;
    use core::{
        cell::UnsafeCell,
        ptr::NonNull,
        sync::atomic::{AtomicU32, Ordering::*},
    };

    struct Hardware {
        ports: [UartConfig; 2],
        revision: Id,
    }
    struct Slot(UnsafeCell<MaybeUninit<Hardware>>);
    // SAFETY: only the successful EMPTY -> READING transition can write.
    // From READY onward there are only shared readers, including on retry.
    unsafe impl Sync for Slot {}
    static SLOT: Slot = Slot(UnsafeCell::new(MaybeUninit::uninit()));
    const EMPTY: u32 = 0;
    const READING: u32 = 1;
    const READY: u32 = 2;
    static PHASE: AtomicU32 = AtomicU32::new(EMPTY);

    unsafe extern "C" {
        fn coffee_profile_read(
            capacity: usize,
            size: &mut usize,
            digest: &mut [u8; 32],
        ) -> Option<NonNull<u8>>;
        fn coffee_profile_release(bytes: NonNull<u8>);
    }

    struct Document(NonNull<u8>);

    impl Drop for Document {
        #[inline(always)]
        fn drop(&mut self) {
            // SAFETY: exactly one document owns the driver's allocation.
            unsafe { coffee_profile_release(self.0) };
        }
    }

    #[inline(always)]
    fn load() -> Option<Hardware> {
        let mut size = 0;
        let mut digest = [0; 32];
        // SAFETY: both outputs are live through the synchronous read. The
        // driver returns the owned, initialized bytes it hashed, or null.
        // One extra byte distinguishes a full document from a longer
        // file with a valid prefix. The decoder owns the size rule.
        const CAPACITY: usize = profile::MAX_BYTES + 1;
        let document = Document(unsafe { coffee_profile_read(CAPACITY, &mut size, &mut digest) }?);
        if size > CAPACITY {
            return None;
        }
        // SAFETY: the decoder borrows only that prefix. No file pointers
        // survive the drop on success or on a malformed hardware profile.
        let input = unsafe { core::slice::from_raw_parts(document.0.as_ptr(), size) };
        Some(Hardware {
            ports: profile::decode(input)?,
            revision: crate::snapshots::digest_hex(&digest),
        })
    }

    #[inline(never)]
    #[cfg_attr(
        not(target_arch = "xtensa"),
        unsafe(export_name = "coffee_profile_acquire")
    )]
    pub(crate) extern "C" fn acquire() -> bool {
        // Reserve before mounting the partition. No retry reads flash
        // while a previous acquisition still holds the file buffer.
        if let Err(state) = PHASE.compare_exchange(EMPTY, READING, Acquire, Acquire) {
            return state == READY;
        }
        let Some(profile) = load() else {
            PHASE.store(EMPTY, Release);
            return false;
        };
        // SAFETY: only the holder of READING can publish either field.
        unsafe { (*SLOT.0.get()).write(profile) };
        PHASE.store(READY, Release);
        true
    }

    fn get() -> Option<&'static Hardware> {
        // SAFETY: the release above publishes both fields together, permanently.
        (PHASE.load(Acquire) == READY).then(|| unsafe { (*SLOT.0.get()).assume_init_ref() })
    }

    #[inline(never)]
    pub(crate) fn revision() -> &'static Id {
        get().map_or(&[0; 65], |profile| &profile.revision)
    }

    #[unsafe(no_mangle)]
    extern "C" fn coffee_uart_profile_revision(out: &mut MaybeUninit<Id>) {
        out.write(*revision());
    }

    fn port(index: u32) -> Option<&'static UartConfig> {
        get()?.ports.get(index as usize)
    }

    pub(crate) fn baudrate(index: u32) -> i32 {
        port(index).map_or(0, |port| port.baudrate)
    }

    #[unsafe(no_mangle)]
    extern "C" fn coffee_uart_port_config(index: u32, out: &mut MaybeUninit<UartConfig>) -> bool {
        let Some(config) = port(index) else {
            return false;
        };
        out.write(*config);
        true
    }
}
