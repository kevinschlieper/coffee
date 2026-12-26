//! The expected image alone can install its identity in panic storage.
//! The deliberate failure test also requires the bootloader's pending flag.
#![forbid(unsafe_code)]
use super::{Authority, Id, PENDING, valid_authority};
pub(super) fn candidate<'a>(
    record: &'a Authority,
    main: bool,
    release: Option<&Id>,
) -> Option<(u8, &'a super::Slot)> {
    let slot = record.alternate();
    let image = &record.slots[slot];
    (main && record.state == PENDING && valid_authority(record) && release == Some(&image.release))
        .then_some((slot as u8, image))
}
pub(super) fn hold(record: &Authority, main: bool, pending: bool) -> bool {
    main && pending && record.state == PENDING && record.fail_boot != 0 && valid_authority(record)
}
#[cfg(any(feature = "watch-host", target_arch = "xtensa"))]
pub(in crate::ota) fn inspect(memory: &mut Authority) -> (bool, bool) {
    use crate::ota::watch_adapter as io;
    let present = super::nvs::load(memory) == super::authority::Lookup::Present;
    let (main, state) = io::running();
    let recorded = present
        && candidate(memory, main, io::release()).is_some_and(|(slot, image)| {
            io::stamp(&image.digest, &image.release, memory.generation(), slot)
        });
    (
        recorded,
        present && hold(memory, main, state == crate::ota::Boot::Pending),
    )
}
