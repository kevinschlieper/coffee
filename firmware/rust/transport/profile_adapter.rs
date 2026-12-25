//! Read the release partition before the VM mounts it. A complete, immutable
//! profile is published once. Neither a retry nor a soft reset can change it.
use super::{UartConfig, profile};
use core::mem::MaybeUninit;

#[inline(never)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_machine_profile_decode(
    bytes: *const u8,
    size: usize,
    out: Option<&mut MaybeUninit<[UartConfig; 2]>>,
) -> bool {
    let Some(out) = out else { return false };
    if bytes.is_null() || size > 4096 {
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

    pub(crate) fn ready() -> bool {
        PHASE.load(Acquire) == READY
    }

    #[unsafe(no_mangle)]
    extern "C" fn coffee_profile_requested() -> bool {
        PHASE.load(Acquire) == EMPTY
    }

    // SAFETY: the boot driver lends the exact byte range that it hashed
    // and its digest until return. A failed read supplies a null pointer.
    #[inline(never)]
    #[unsafe(no_mangle)]
    unsafe extern "C" fn coffee_machine_profile_load(
        bytes: *const u8,
        size: usize,
        digest: &[u8; 32],
    ) -> bool {
        if let Err(state) = PHASE.compare_exchange(EMPTY, READING, Acquire, Acquire) {
            return state == READY;
        }
        let mut ports = MaybeUninit::uninit();
        let ok = unsafe { coffee_machine_profile_decode(bytes, size, Some(&mut ports)) };
        if !ok {
            PHASE.store(EMPTY, Release);
            return false;
        }
        // SAFETY: decode initialized both ports. We are still the sole writer.
        unsafe {
            (*SLOT.0.get()).write(Hardware {
                ports: ports.assume_init(),
                revision: crate::snapshots::digest_hex(digest),
            })
        };
        PHASE.store(READY, Release);
        true
    }

    fn get() -> Option<&'static Hardware> {
        // SAFETY: the release above publishes both fields together, permanently.
        ready().then(|| unsafe { (*SLOT.0.get()).assume_init_ref() })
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
