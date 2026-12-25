//! A timeout is secondary evidence. A genuine panic of this candidate
//! always wins, even when it came from an earlier boot.
#![forbid(unsafe_code)]
use super::{CANDIDATE, generation, rtc};
use crate::snapshots::{
    PANIC_FLAG_BOOT_TIMEOUT as TIMEOUT, PANIC_WRITING_MAGIC as WRITING, PanicRecord,
};

const _: () = assert!(size_of::<PanicRecord>() == 384);

pub(crate) struct Slot {
    pub(crate) index: u32,
    pub(crate) commit: u32,
    pub(crate) checksum: u32,
}

#[inline(never)]
pub(crate) fn record(elapsed: u32, limit: u32) -> bool {
    if limit == 0 {
        return false;
    }
    let mut context = core::mem::MaybeUninit::uninit();
    let Ok(c) = rtc::read(&mut context) else {
        return false;
    };
    if c.flags & CANDIDATE == 0 || c.transaction_id[0] == 0 || c.release_id[0] == 0 {
        return false;
    }

    let mut free = None;
    let mut oldest = None;
    let mut record = core::mem::MaybeUninit::uninit();
    for index in 0..2 {
        let (r, valid, trial) = rtc::slot(index, &mut record);
        let slot = Slot {
            index,
            commit: r.commit,
            checksum: r.checksum,
        };
        if !valid {
            if r.commit != WRITING && free.is_none() {
                free = Some(slot);
            }
            continue;
        }
        if r.transaction_id == c.transaction_id && r.release_id == c.release_id {
            if r.flags & TIMEOUT == 0 {
                continue;
            }
            if r.context_generation == c.generation {
                if trial == Some(generation(c)) {
                    return true;
                }
                continue;
            }
        }
        if oldest
            .as_ref()
            .is_none_or(|(age, _)| r.context_generation < *age)
        {
            oldest = Some((r.context_generation, slot));
        }
    }
    let choice = free.or_else(|| oldest.map(|(_, slot)| slot));
    choice.is_some_and(|slot| rtc::save_timeout(slot, c.generation, elapsed, limit))
}
