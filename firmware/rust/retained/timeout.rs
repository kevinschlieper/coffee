//! A timeout is secondary evidence. A genuine panic of this candidate
//! always wins, even when it came from an earlier boot.
#![forbid(unsafe_code)]
use super::{CANDIDATE, generation, rtc};
use crate::snapshots::{
    PANIC_BOOT_TIMEOUT_EXCEPTION, PANIC_EXTENSION_FLAG_BOOT_TIMEOUT as FLAG,
    PANIC_EXTENSION_FLAGS_OFFSET as FLAGS, PANIC_EXTENSION_LENGTH_OFFSET as LENGTH,
    PANIC_EXTENSION_MAGIC as MAGIC, PANIC_EXTENSION_MAGIC_OFFSET as ID,
    PANIC_EXTENSION_MARKER as MARKER, PANIC_EXTENSION_MARKER_OFFSET as START,
    PANIC_EXTENSION_TIMEOUT_BYTES as SIZE, PANIC_EXTENSION_TIMEOUT_DEADLINE_MS_OFFSET as DEADLINE,
    PANIC_EXTENSION_TIMEOUT_ELAPSED_MS_OFFSET as ELAPSED,
    PANIC_EXTENSION_TIMEOUT_GENERATION_OFFSET as TRIAL,
    PANIC_EXTENSION_TIMEOUT_SLOT_OFFSET as SLOT, PANIC_EXTENSION_TIMEOUT_VERSION as VERSION,
    PANIC_EXTENSION_VERSION_OFFSET as SCHEMA, PANIC_FLAG_BOOT_TIMEOUT as TIMEOUT,
    PANIC_WRITING_MAGIC as WRITING, PanicContext, PanicRecord,
};

const _: () = assert!(size_of::<PanicRecord>() == 384);

struct Slot {
    index: u32,
    commit: u32,
    checksum: u32,
}

// Write fixed-width RTC words directly. A dynamic slice copy here pulled
// a length-mismatch panic and formatting into the watchdog on Xtensa.
#[inline(always)]
fn word<const AT: usize>(bytes: &mut [u8; 129], value: u32) {
    [bytes[AT], bytes[AT + 1], bytes[AT + 2], bytes[AT + 3]] = value.to_le_bytes();
}

fn matches(bytes: &[u8; 129], trial: u32) -> bool {
    bytes[START] == MARKER as u8
        && bytes[ID..ID + 4] == MAGIC.to_le_bytes()
        && bytes[SCHEMA..SCHEMA + 2] == (VERSION as u16).to_le_bytes()
        && bytes[LENGTH..LENGTH + 2] == (SIZE as u16).to_le_bytes()
        && u32::from_le_bytes([
            bytes[FLAGS],
            bytes[FLAGS + 1],
            bytes[FLAGS + 2],
            bytes[FLAGS + 3],
        ]) & FLAG
            != 0
        && bytes[TRIAL..TRIAL + 4] == trial.to_le_bytes()
}

// Reuse the last detached slot. No registers, fault address or extension
// from that slot can become part of a new timeout.
fn write(r: &mut PanicRecord, c: &PanicContext, elapsed: u32, limit: u32) {
    *r = PanicRecord::EMPTY;
    r.flags = TIMEOUT;
    r.core = u32::MAX;
    r.exception = PANIC_BOOT_TIMEOUT_EXCEPTION;
    r.context_generation = c.generation;
    r.transaction_id = c.transaction_id;
    r.release_id = c.release_id;
    r.runtime_id = c.runtime_id;
    r.firmware_version = c.firmware_version;
    let bytes = &mut r.reserved;
    bytes[START] = MARKER as u8;
    word::<ID>(bytes, MAGIC);
    [bytes[SCHEMA], bytes[SCHEMA + 1]] = (VERSION as u16).to_le_bytes();
    [bytes[LENGTH], bytes[LENGTH + 1]] = (SIZE as u16).to_le_bytes();
    word::<FLAGS>(bytes, FLAG);
    word::<TRIAL>(bytes, generation(c));
    word::<ELAPSED>(bytes, elapsed);
    word::<DEADLINE>(bytes, limit);
    bytes[SLOT] = c.reserved[4];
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
    let mut r = PanicRecord::EMPTY;
    for index in 0..2 {
        let valid = rtc::slot(index, &mut r);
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
                if matches(&r.reserved, generation(c)) {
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
    let Some(slot) = free.or_else(|| oldest.map(|(_, slot)| slot)) else {
        return false;
    };
    write(&mut r, c, elapsed, limit);
    rtc::save(slot.index, slot.commit, slot.checksum, &r)
}
