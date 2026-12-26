//! Two-slot USB update authority. Persist a known-good descriptor before
//! truncating the other slot and persist Pending before erasing the main app.
//! No receipt from the device can promote an unverified upload.
use super::record::{Id, MAX_IMAGE, crc32};
mod record_adapter;
use core::mem::offset_of;
#[cfg_attr(
    not(any(feature = "update-host", target_arch = "xtensa")),
    allow(dead_code)
)]
pub(super) mod authority;
#[cfg_attr(
    not(any(feature = "update-host", target_arch = "xtensa")),
    allow(dead_code)
)]
mod install;
#[cfg(any(
    feature = "watch-host",
    feature = "recovery-host",
    feature = "update-host",
    target_arch = "xtensa"
))]
pub(super) mod nvs;
#[cfg(any(
    feature = "watch-host",
    feature = "recovery-host",
    feature = "update-host",
    target_arch = "xtensa"
))]
pub(super) mod nvs_adapter;
#[cfg_attr(
    not(any(feature = "update-host", target_arch = "xtensa")),
    allow(dead_code)
)]
pub(super) mod receive;
#[cfg(any(feature = "update-host", target_arch = "xtensa"))]
pub(super) mod sender;
#[cfg(any(feature = "status-host", target_arch = "xtensa"))]
pub(super) mod status;
pub(super) mod trial;
#[cfg(any(feature = "update-host", target_arch = "xtensa"))]
pub(super) mod wire;
#[cfg(any(feature = "update-host", target_arch = "xtensa"))]
pub(super) mod worker;

const GOOD: u8 = 1;
const READY: u8 = 2;
const PENDING: u8 = 3;
const ROLLBACK: u8 = 4;
const MAGIC: [u8; 8] = *b"CFSLOT01";
const VERSION: [u8; 2] = 1u16.to_le_bytes();
const LENGTH: [u8; 2] = (size_of::<Authority>() as u16).to_le_bytes();

#[repr(C)]
#[derive(Clone, Copy)]
struct Slot {
    size: [u8; 4],
    digest: Id,
    release: Id,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Authority {
    magic: [u8; 8],
    version: [u8; 2],
    length: [u8; 2],
    generation: [u8; 4],
    state: u8,
    good: u8,
    fail_boot: u8,
    reserved: u8,
    slots: [Slot; 2],
    crc: [u8; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Upload {
    size: u32,
    digest: Id,
    release: Id,
    target: u8,
    fail_boot: u8,
}

const _: () = {
    assert!(size_of::<Upload>() == 136);
    assert!(align_of::<Authority>() == 1);
    assert!(size_of::<Authority>() == 292);
    assert!(offset_of!(Authority, crc) == 288);
};

fn valid_id(id: &Id) -> bool {
    id[64] == 0 && id[..64].iter().all(u8::is_ascii_hexdigit)
}

#[forbid(unsafe_code)]
impl Slot {
    const EMPTY: Self = Self {
        size: [0; 4],
        digest: [0; 65],
        release: [0; 65],
    };

    fn empty(&self) -> bool {
        self.size == [0; 4] && self.digest[0] == 0 && self.release[0] == 0
    }

    fn valid(&self) -> bool {
        (1..=MAX_IMAGE).contains(&u32::from_le_bytes(self.size))
            && valid_id(&self.digest)
            && valid_id(&self.release)
    }
}

#[forbid(unsafe_code)]
impl Authority {
    fn crc(&self) -> u32 {
        crc32(&self.bytes()[..offset_of!(Authority, crc)])
    }

    fn seal(&mut self) {
        self.magic = MAGIC;
        self.version = VERSION;
        self.length = LENGTH;
        self.reserved = 0;
        self.crc = self.crc().to_le_bytes();
    }

    fn generation(&self) -> u32 {
        u32::from_le_bytes(self.generation)
    }
    fn good_index(&self) -> usize {
        usize::from(self.good & 1)
    }
    fn alternate(&self) -> usize {
        self.good_index() ^ 1
    }

    fn advance(&mut self, state: u8) -> bool {
        let Some(next) = self.generation().checked_add(1) else {
            return false;
        };
        self.state = state;
        self.generation = next.to_le_bytes();
        if matches!(state, GOOD | ROLLBACK) {
            self.fail_boot = 0;
        }
        self.seal();
        true
    }
}

#[forbid(unsafe_code)]
#[inline(never)]
fn valid_authority(record: &Authority) -> bool {
    if record.magic != MAGIC
        || record.version != VERSION
        || record.length != LENGTH
        || record.generation() == 0
        || record.good > 1
        || record.fail_boot > 1
        || record.reserved != 0
        || record.crc != record.crc().to_le_bytes()
        || !record.slots[record.good_index()].valid()
    {
        return false;
    }
    let other = &record.slots[record.alternate()];
    match record.state {
        GOOD => record.fail_boot == 0 && (other.empty() || other.valid()),
        READY | PENDING => other.valid(),
        ROLLBACK => record.fail_boot == 0 && other.valid(),
        _ => false,
    }
}

#[repr(i32)]
pub enum Confirmation {
    Reject = 0,
    Valid = 1,
    Promote = 2,
    Rollback = 3,
}

#[cfg(any(feature = "recovery-host", target_arch = "xtensa"))]
mod flash;
pub(super) mod recover;
pub(super) mod recover_adapter;

#[cfg(any(
    feature = "recovery-host",
    feature = "image-host",
    feature = "update-host",
    target_arch = "xtensa"
))]
pub(in crate::ota) use crate::snapshots::digest_hex as hex;
