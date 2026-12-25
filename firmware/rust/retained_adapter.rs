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

// Keep the detached context in the caller's slot. Returning the 256-byte
// record and its fallback by value put three copies on the update stack.
pub(super) fn read(
    out: &mut MaybeUninit<PanicContext>,
) -> Result<&mut PanicContext, &mut MaybeUninit<PanicContext>> {
    // SAFETY: only a complete validated copy can be read. On failure the
    // caller may reuse the same storage, but must first initialize it.
    if unsafe { coffee_rtc_context_read(out) } {
        Ok(unsafe { out.assume_init_mut() })
    } else {
        Err(out)
    }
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

#[cfg(any(target_arch = "xtensa", feature = "watch-host"))]
pub(super) fn slot(
    index: u32,
    record: &mut MaybeUninit<crate::snapshots::PanicRecord>,
) -> (&crate::snapshots::PanicRecord, bool, Option<u32>) {
    use crate::snapshots::PanicRecord;
    unsafe extern "C" {
        fn coffee_rtc_slot_read(
            index: u32,
            record: &mut MaybeUninit<PanicRecord>,
            trial: &mut u32,
        ) -> u8;
    }
    let mut trial = 0;
    // SAFETY: the two core slots are always copied in full, even if the
    // checksum or commit word subsequently fails validation.
    unsafe {
        let status = coffee_rtc_slot_read(index, record, &mut trial);
        (
            record.assume_init_ref(),
            status != 0,
            (status == 2).then_some(trial),
        )
    }
}

#[cfg(any(target_arch = "xtensa", feature = "watch-host"))]
pub(super) fn save_timeout(
    slot: crate::retained::timeout::Slot,
    generation: u32,
    elapsed: u32,
    limit: u32,
) -> bool {
    unsafe extern "C" {
        safe fn coffee_rtc_timeout_commit(
            index: u32,
            commit: u32,
            checksum: u32,
            generation: u32,
            elapsed: u32,
            limit: u32,
        ) -> bool;
    }
    coffee_rtc_timeout_commit(
        slot.index,
        slot.commit,
        slot.checksum,
        generation,
        elapsed,
        limit,
    )
}

#[cfg(all(feature = "watch-host", not(target_arch = "xtensa")))]
mod witness {
    use crate::{client::Id, retained};

    #[unsafe(no_mangle)]
    extern "C" fn coffee_test_timeout(elapsed: u32, deadline: u32) -> bool {
        retained::timeout::record(elapsed, deadline)
    }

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
