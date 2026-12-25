//! Boot identity for the retained crash records. A trial follows only the
//! matching release. No callback or VM string is part of the RTC image.
#![forbid(unsafe_code)]
use crate::{
    client::Id,
    retained_adapter as rtc,
    snapshots::{PANIC_CONTEXT_FLAG_CANDIDATE as CANDIDATE, PanicContext},
};
#[cfg(any(target_arch = "xtensa", feature = "watch-host"))]
pub(crate) mod timeout;
use core::mem::MaybeUninit;
const NONE: u8 = u8::MAX;
const _: () = assert!(size_of::<PanicContext>() == 256);

#[cfg(any(
    target_arch = "xtensa",
    feature = "watch-host",
    feature = "startup-host"
))]
fn generation(c: &PanicContext) -> u32 {
    let [b0, b1, b2, b3, ..] = c.reserved;
    u32::from_le_bytes([b0, b1, b2, b3])
}

fn label(bytes: &[u8]) -> bool {
    bytes.iter().all(|&b| (b' '..=b'~').contains(&b))
}

fn full(id: &Id) -> bool {
    id[64] == 0 && label(&id[..64])
}

#[cfg(any(
    target_arch = "xtensa",
    feature = "watch-host",
    feature = "startup-host"
))]
#[inline(never)]
pub(crate) fn candidate(expected: &Id, tx: Option<&mut Id>) -> Option<(u32, u8)> {
    let mut scratch = MaybeUninit::uninit();
    let c = rtc::read(&mut scratch).ok()?;
    if c.flags & CANDIDATE == 0
        || !full(expected)
        || c.release_id != *expected
        || !full(&c.transaction_id)
    {
        return None;
    }
    if let Some(out) = tx {
        *out = c.transaction_id;
    }
    let slot = c.reserved[4];
    let trial = generation(c);
    Some((trial, if trial != 0 && slot < 2 { slot } else { NONE }))
}

#[cfg(any(
    target_arch = "xtensa",
    feature = "watch-host",
    feature = "update-host"
))]
fn next(scratch: &mut MaybeUninit<PanicContext>) -> &mut PanicContext {
    let c = rtc::read(scratch).unwrap_or_else(|empty| empty.write(PanicContext::EMPTY));
    c.generation = c.generation.wrapping_add(1).max(1);
    c.runtime_id.fill(0);
    c.firmware_version.fill(0);
    c
}

#[cfg(any(
    target_arch = "xtensa",
    feature = "watch-host",
    feature = "update-host"
))]
#[inline(never)]
pub(crate) fn stage(tx: &Id, release: &Id, trial: Option<(u32, u8)>) -> bool {
    if !full(tx) || !full(release) || matches!(trial, Some((0, _)) | Some((_, 2..))) {
        return false;
    }
    let mut scratch = MaybeUninit::uninit();
    let c = next(&mut scratch);
    c.transaction_id = *tx;
    c.release_id = *release;
    c.flags = CANDIDATE;
    let (generation, slot) = trial.unwrap_or((0, NONE));
    c.reserved.fill(0);
    let [b0, b1, b2, b3, ..] = &mut c.reserved;
    [*b0, *b1, *b2, *b3] = generation.to_le_bytes();
    c.reserved[4] = slot;
    rtc::commit(c)
}

#[cfg(any(target_arch = "xtensa", feature = "watch-host"))]
pub(super) fn running(release: &[u8], runtime: &[u8], version: &[u8]) -> bool {
    use crate::snapshots::{PANIC_CONTEXT_FLAG_RUNNING as RUNNING, copy_text};
    if release.len() != 64
        || !(1..=32).contains(&runtime.len())
        || !(1..=23).contains(&version.len())
        || !label(release)
        || !label(runtime)
        || !label(version)
    {
        return false;
    }
    rtc::prepare();
    let mut scratch = MaybeUninit::uninit();
    let c = next(&mut scratch);
    if c.release_id[..64] != *release {
        c.transaction_id.fill(0);
    }
    if c.transaction_id[0] == 0 || c.flags & CANDIDATE == 0 {
        c.reserved[..4].fill(0);
        c.reserved[4] = NONE;
        c.flags = RUNNING;
    } else {
        c.flags = RUNNING | CANDIDATE;
    }
    c.reserved[5..].fill(0);
    copy_text(&mut c.release_id, release);
    copy_text(&mut c.runtime_id, runtime);
    copy_text(&mut c.firmware_version, version);
    rtc::commit(c)
}
