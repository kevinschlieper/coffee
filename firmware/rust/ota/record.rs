//! SD journal version 1. The CRC covers the wire bytes, including reserved
//! bytes. There is no implicit alignment or host-endian integer on disk.
#![forbid(unsafe_code)]
use super::record_adapter::{coffee_ota_record_crc32, coffee_ota_record_valid};
use super::{
    BACKUP_VERIFIED, MAIN_CONFIRMING, MAIN_SELECTED, RESTORE_SELECTED, ROLLBACK_CONFIRMING, STAGED,
};
use core::mem::offset_of;

const MAGIC: [u8; 8] = *b"COFOTA1\0";
const VERSION: [u8; 2] = 1u16.to_le_bytes();
pub(super) const MAX_IMAGE: u32 = 0xe00000;
pub(super) type Id = [u8; 65];

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Record {
    magic: [u8; 8],
    version: [u8; 2],
    length: [u8; 2],
    generation: [u8; 4],
    pub(super) phase: u8,
    reserved: [u8; 3],
    pub(super) candidate_bytes: [u8; 4],
    backup_bytes: [u8; 4],
    pub(super) transaction: Id,
    pub(super) previous: Id,
    pub(super) candidate: Id,
    pub(super) candidate_digest: Id,
    pub(super) backup_digest: Id,
    crc: [u8; 4],
}

const LENGTH: [u8; 2] = (size_of::<Record>() as u16).to_le_bytes();
const _: () = {
    assert!(align_of::<Record>() == 1);
    assert!(size_of::<Record>() == 357);
    assert!(offset_of!(Record, crc) == 353);
};

pub(super) use crate::client::lower_hex as hex;

pub(super) fn valid_id(id: &Id) -> bool {
    id[64] == 0 && id[..64].iter().copied().all(hex)
}

impl Record {
    #[cfg(any(feature = "update-host", feature = "sd-host", target_arch = "xtensa"))]
    pub(super) fn backup_size(&self) -> u32 {
        u32::from_le_bytes(self.backup_bytes)
    }

    pub(super) fn start(
        &mut self,
        generation: u32,
        transaction: &Id,
        previous: &Id,
        candidate: &Id,
        bytes: u32,
        digest: &Id,
    ) -> bool {
        self.generation = generation.to_le_bytes();
        self.phase = STAGED;
        self.candidate_bytes = bytes.to_le_bytes();
        self.transaction = *transaction;
        self.previous = *previous;
        self.candidate = *candidate;
        self.candidate_digest = *digest;
        self.backup_digest = [0; 65];
        self.backup_bytes = [0; 4];
        self.seal();
        coffee_ota_record_valid(Some(self))
    }

    pub(super) fn backup(&mut self, bytes: u32, digest: &Id) -> bool {
        self.backup_bytes = bytes.to_le_bytes();
        self.backup_digest = *digest;
        self.advance_to(BACKUP_VERIFIED);
        coffee_ota_record_valid(Some(self))
    }

    pub(super) fn generation(&self) -> u32 {
        u32::from_le_bytes(self.generation)
    }

    pub(super) fn seal(&mut self) {
        self.magic = MAGIC;
        self.version = VERSION;
        self.length = LENGTH;
        self.reserved = [0; 3];
        self.crc = coffee_ota_record_crc32(Some(self)).to_le_bytes();
    }

    fn advance_to(&mut self, phase: u8) {
        self.generation = self.generation().wrapping_add(1).max(1).to_le_bytes();
        self.phase = phase;
        self.seal();
    }

    pub(super) fn successor(&self, phase: u8, next: &mut Self) {
        *next = *self;
        next.advance_to(phase);
    }
}

impl Record {
    pub(super) fn checksum(&self) -> u32 {
        crc32(&self.bytes()[..offset_of!(Record, crc)])
    }
}

pub(super) fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & (0u32.wrapping_sub(crc & 1)));
        }
    }
    !crc
}

impl Record {
    pub(super) fn valid(&self) -> bool {
        if self.magic != MAGIC
            || self.version != VERSION
            || self.length != LENGTH
            || self.generation() == 0
            || !(STAGED..=ROLLBACK_CONFIRMING).contains(&self.phase)
            || !valid_id(&self.transaction)
            || !valid_id(&self.previous)
            || !valid_id(&self.candidate)
            || !valid_id(&self.candidate_digest)
            || !(1..=MAX_IMAGE).contains(&u32::from_le_bytes(self.candidate_bytes))
            || coffee_ota_record_crc32(Some(self)).to_le_bytes() != self.crc
        {
            return false;
        }
        let bytes = u32::from_le_bytes(self.backup_bytes);
        if self.phase == STAGED {
            bytes == 0 && self.backup_digest[0] == 0
        } else {
            (1..=MAX_IMAGE).contains(&bytes) && valid_id(&self.backup_digest)
        }
    }
}

// Both activation and health checks must reach this same fail-closed
// decision as a separately verifiable vertex in the linked image.
#[inline(always)]
pub(super) fn untracked_boot_decision(present: bool, record: Option<&Record>) -> i32 {
    match (present, record) {
        (false, None) => 0,
        (true, Some(r))
            if coffee_ota_record_valid(Some(r))
                && !matches!(
                    r.phase,
                    MAIN_SELECTED | RESTORE_SELECTED | MAIN_CONFIRMING | ROLLBACK_CONFIRMING
                ) =>
        {
            0
        }
        _ => -1,
    }
}

// Only completely read records participate, even if a failed read
// happened to fill a valid record before a trailing-byte or close error.
#[inline(never)]
pub(super) fn select(first: Option<&Record>, second: Option<&Record>) -> Option<u8> {
    let a = first.filter(|r| coffee_ota_record_valid(Some(r)));
    let b = second.filter(|r| coffee_ota_record_valid(Some(r)));
    let choose_second = match (a, b) {
        (None, None) => return None,
        (None, _) => true,
        (_, None) => false,
        (Some(a), Some(b)) if a.generation() == b.generation() => {
            if a.bytes() != b.bytes() {
                return None;
            }
            false
        }
        // Serial number arithmetic, including wrap through generation one.
        (Some(a), Some(b)) => (b.generation().wrapping_sub(a.generation()) as i32) > 0,
    };
    Some(choose_second.into())
}
