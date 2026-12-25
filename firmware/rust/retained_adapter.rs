//! Only the driver touches volatile RTC memory. The workspace passes
//! complete immutable strings, borrowed up to the synchronous return.
use crate::snapshots::PanicContext;
use core::mem::MaybeUninit;

unsafe extern "C" {
    fn coffee_rtc_context_read(out: &mut MaybeUninit<PanicContext>) -> bool;
    #[cfg(any(
        target_arch = "xtensa",
        feature = "watch-host",
        feature = "update-host"
    ))]
    #[link_name = "coffee_rtc_context_commit"]
    pub(super) safe fn commit(context: &PanicContext) -> bool;
    #[cfg(any(target_arch = "xtensa", feature = "watch-host"))]
    #[link_name = "coffee_panic_record_prepare_boot"]
    pub(super) safe fn prepare();
}

pub(super) fn read() -> Option<PanicContext> {
    let mut out = MaybeUninit::uninit();
    // SAFETY: the driver validates a complete detached copy on success.
    unsafe { coffee_rtc_context_read(&mut out).then(|| out.assume_init()) }
}

#[cfg(any(target_arch = "xtensa", feature = "watch-host"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_panic_record_running(
    release: *const u8,
    release_len: usize,
    runtime: *const u8,
    runtime_len: usize,
    version: *const u8,
    version_len: usize,
) -> bool {
    // SAFETY: all three strings are rooted and immutable under the GIL.
    unsafe {
        crate::retained::running(
            core::slice::from_raw_parts(release, release_len),
            core::slice::from_raw_parts(runtime, runtime_len),
            core::slice::from_raw_parts(version, version_len),
        )
    }
}

#[cfg(all(feature = "watch-host", not(target_arch = "xtensa")))]
mod witness {
    use crate::{client::Id, retained};

    #[unsafe(no_mangle)]
    extern "C" fn coffee_test_stage(tx: &Id, release: &Id, generation: u32, slot: u8) -> bool {
        let trial = (slot != u8::MAX).then_some((generation, slot));
        retained::stage(tx, release, trial)
    }
    #[unsafe(no_mangle)]
    extern "C" fn coffee_test_candidate(
        release: &Id,
        tx: Option<&mut Id>,
        generation: &mut u32,
        slot: &mut u8,
    ) -> bool {
        let Some(info) = retained::candidate(release, tx) else {
            return false;
        };
        (*generation, *slot) = info;
        true
    }
}
