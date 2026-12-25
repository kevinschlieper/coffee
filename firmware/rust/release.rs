//! Immutable release payload. A workspace stream keeps only a cursor and
//! a slice of this firmware's flash. Never accept a truncated asset path.
#![forbid(unsafe_code)]
use super::release_adapter::Asset;

pub(super) fn find(assets: &[Asset], path: &[u8], size: usize) -> Option<usize> {
    let (index, asset) = assets
        .iter()
        .enumerate()
        .find(|(_, asset)| asset.path() == path)?;
    let end = (asset.offset as usize).checked_add(asset.length as usize)?;
    (end <= size).then_some(index)
}

pub(super) fn identity(version: bool, tag: &[u8], value: &[u8]) -> Option<usize> {
    let prefix: &[u8] = if version {
        b"COFFEE_FIRMWARE_VERSION:"
    } else {
        b"COFFEE_RELEASE_ID:"
    };
    (tag.strip_prefix(prefix)? == value).then_some(value.len())
}

pub(super) fn read(size: usize, position: usize, requested: usize, exact: bool) -> Option<usize> {
    let available = size.checked_sub(position)?;
    if exact && (requested > 4096 || requested > available) {
        return None;
    }
    Some(requested.min(available))
}

pub(super) fn seek(size: usize, position: usize, origin: i32, delta: i64) -> Option<usize> {
    let base = match origin {
        0 => 0,
        1 => position,
        2 => size,
        _ => return None,
    };
    let next = base.checked_add_signed(isize::try_from(delta).ok()?)?;
    (next <= size).then_some(next)
}
