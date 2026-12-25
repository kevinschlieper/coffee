//! SD journal wire format and C string boundaries. Only image markers
//! supplied by the two firmware drivers have static lifetime.
use super::record::{self, Id, Record, hex};
#[cfg(not(target_arch = "xtensa"))]
use super::{
    STAGED,
    record::{MAX_IMAGE, select},
};
#[cfg(not(target_arch = "xtensa"))]
use core::mem::MaybeUninit;

impl Record {
    pub(super) fn bytes(&self) -> &[u8; 357] {
        // SAFETY: every field contains initialized bytes, and the layout has no padding.
        unsafe { &*core::ptr::from_ref(self).cast() }
    }
}

// SAFETY: the source supplies a C string through its terminator or at
// least 65 readable bytes. Never form an array from a shorter string.
unsafe fn checked<const UPPER: bool>(src: *const u8) -> Option<*const Id> {
    if src.is_null() {
        return None;
    }
    for i in 0..64 {
        let b = unsafe { *src.add(i) };
        if !(hex(b) || UPPER && (b'A'..=b'F').contains(&b)) {
            return None;
        }
    }
    (unsafe { *src.add(64) } == 0).then_some(src.cast())
}

// A VM or host argument is valid only for this call. Bound its view
// by the local argument borrow, even after the length check succeeds.
pub(super) unsafe fn read_hex<const UPPER: bool>(src: &*const u8) -> Option<&Id> {
    unsafe { Some(&*checked::<UPPER>(*src)?) }
}
pub(super) unsafe fn read_id(src: &*const u8) -> Option<&Id> {
    unsafe { read_hex::<false>(src) }
}

#[cfg(any(
    feature = "watch-host",
    feature = "update-host",
    target_arch = "xtensa"
))]
pub(super) unsafe fn embedded(src: *const u8) -> Option<&'static Id> {
    // SAFETY: the caller supplies the immutable release marker, never VM data.
    unsafe { Some(&*checked::<true>(src)?) }
}

// The journal gates track these three operations independently in the
// linked main and recovery images.
#[inline(never)]
#[unsafe(no_mangle)]
pub(super) extern "C" fn coffee_ota_record_crc32(record: Option<&Record>) -> u32 {
    record.map_or(0, Record::checksum)
}

#[inline(never)]
#[unsafe(no_mangle)]
pub(super) extern "C" fn coffee_ota_record_valid(record: Option<&Record>) -> bool {
    record.is_some_and(Record::valid)
}

#[inline(never)]
#[unsafe(no_mangle)]
pub(super) extern "C" fn coffee_ota_untracked_boot_decision(
    present: bool,
    record: Option<&Record>,
) -> i32 {
    record::untracked_boot_decision(present, record)
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_ota_record_seal(record: Option<&mut Record>) {
    if let Some(record) = record {
        record.seal();
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub extern "C" fn coffee_ota_classify_state_lookup(result: i32, success: i32, missing: i32) -> i32 {
    if result == success {
        1
    } else if result == missing {
        0
    } else {
        -1
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_ota_record_select(
    first: *const Record,
    second: *const Record,
    selected: *mut Record,
    slot: Option<&mut MaybeUninit<u32>>,
) -> bool {
    let Some(index) = select(unsafe { first.as_ref() }, unsafe { second.as_ref() }) else {
        return false;
    };
    let choose_second = index == 1;
    if !selected.is_null() {
        let source = if choose_second { second } else { first };
        // The output may be one of the slots.
        unsafe { core::ptr::copy(source, selected, 1) };
    }
    if let Some(slot) = slot {
        slot.write(choose_second.into());
    }
    true
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_ota_record_init(
    out: Option<&mut MaybeUninit<Record>>,
    transaction: *const u8,
    previous: *const u8,
    candidate: *const u8,
    bytes: u32,
    digest: *const u8,
) -> bool {
    let Some(out) = out else {
        return false;
    };
    if !(1..=MAX_IMAGE).contains(&bytes) {
        return false;
    }
    let (Some(transaction), Some(previous), Some(candidate), Some(digest)) = (unsafe {
        (
            read_id(&transaction),
            read_id(&previous),
            read_id(&candidate),
            read_id(&digest),
        )
    }) else {
        return false;
    };
    // All-zero is a valid bit pattern for every field.
    let r = out.write(unsafe { core::mem::zeroed() });
    r.start(1, transaction, previous, candidate, bytes, digest)
}

#[cfg(not(target_arch = "xtensa"))]
pub(super) unsafe fn prepare_backup(
    record: Option<&Record>,
    bytes: u32,
    digest: *const u8,
    out: &mut MaybeUninit<Record>,
) -> bool {
    let Some(r) = record else {
        return false;
    };
    if r.phase != STAGED || !coffee_ota_record_valid(Some(r)) || !(1..=MAX_IMAGE).contains(&bytes) {
        return false;
    }
    let Some(digest) = (unsafe { read_id(&digest) }) else {
        return false;
    };
    let next = out.write(*r);
    next.backup(bytes, digest)
}
