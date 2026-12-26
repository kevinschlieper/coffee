//! The NVS record is a byte-aligned wire image. The USB policy receives
//! typed, validated data. Only the comparison driver supplies C strings.
use super::Authority;

impl Authority {
    pub(super) fn bytes(&self) -> &[u8; 292] {
        // SAFETY: every field contains initialized bytes. The parent
        // checks the exact length, CRC offset and absence of padding.
        unsafe { &*core::ptr::from_ref(self).cast() }
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_usb_ota_poc_record_valid(record: Option<&Authority>) -> bool {
    record.is_some_and(super::valid_authority)
}

#[cfg(not(target_arch = "xtensa"))]
mod host {
    use crate::ota::record_adapter::read_hex;
    use crate::ota::usb::*;
    use core::mem::MaybeUninit;

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn coffee_usb_ota_poc_record_init(
        out: Option<&mut MaybeUninit<Authority>>,
        size: u32,
        digest: *const u8,
        release: *const u8,
    ) -> bool {
        let Some(out) = out else {
            return false;
        };
        let record = out.write(Authority::EMPTY);
        let (Some(digest), Some(release)) =
            (unsafe { (read_hex::<true>(&digest), read_hex::<true>(&release)) })
        else {
            return false;
        };
        record.initial(size, digest, release)
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn coffee_usb_ota_poc_begin_upload(
        record: Option<&mut Authority>,
        size: u32,
        digest: *const u8,
        release: *const u8,
        fail: bool,
        out: Option<&mut MaybeUninit<Upload>>,
    ) -> bool {
        let (Some(r), Some(out)) = (record, out) else {
            return false;
        };
        let (Some(digest), Some(release)) =
            (unsafe { (read_hex::<true>(&digest), read_hex::<true>(&release)) })
        else {
            return false;
        };
        let Some(value) = r.begin(size, digest, release, fail) else {
            return false;
        };
        out.write(value);
        true
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn coffee_usb_ota_poc_finish_upload(
        record: Option<&mut Authority>,
        upload: Option<&Upload>,
        size: u32,
        digest: *const u8,
        release: *const u8,
    ) -> bool {
        let (Some(r), Some(up)) = (record, upload) else {
            return false;
        };
        let (Some(digest), Some(release)) =
            (unsafe { (read_hex::<true>(&digest), read_hex::<true>(&release)) })
        else {
            return false;
        };
        r.finish(up, size, digest, release)
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn coffee_usb_ota_poc_candidate_matches(
        record: Option<&Authority>,
        generation: u32,
        slot: u8,
        size: u32,
        digest: *const u8,
        release: *const u8,
    ) -> bool {
        let Some(r) = record else {
            return false;
        };
        let (Some(digest), Some(release)) =
            (unsafe { (read_hex::<true>(&digest), read_hex::<true>(&release)) })
        else {
            return false;
        };
        r.candidate(generation, slot, size, digest, release)
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn coffee_usb_trial_slot(
        record: Option<&Authority>,
        main: bool,
        release: *const u8,
    ) -> i32 {
        let Some(record) = record else {
            return -1;
        };
        trial::candidate(record, main, unsafe { read_hex::<true>(&release) })
            .map_or(-1, |(slot, _)| slot as i32)
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn coffee_usb_ota_poc_runtime_release_matches(
        command: *const u8,
        embedded: *const u8,
    ) -> bool {
        unsafe {
            read_hex::<true>(&command).is_some_and(|id| Some(id) == read_hex::<true>(&embedded))
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn coffee_usb_ota_poc_should_hold_candidate_boot(
        record: Option<&Authority>,
        main: bool,
        pending: bool,
    ) -> bool {
        record.is_some_and(|r| trial::hold(r, main, pending))
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn coffee_usb_ota_poc_confirm(
        record: Option<&Authority>,
        embedded: *const u8,
        out: Option<&mut MaybeUninit<Authority>>,
    ) -> Confirmation {
        use Confirmation::*;
        let (Some(r), Some(out)) = (record, out) else {
            return Reject;
        };
        if !valid_authority(r) {
            return Reject;
        }
        let Some(release) = (unsafe { read_hex::<true>(&embedded) }) else {
            return Reject;
        };
        out.write(*r).confirm(release)
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn coffee_usb_ota_poc_confirm_for_command(
        record: Option<&Authority>,
        command: *const u8,
        embedded: *const u8,
        out: Option<&mut MaybeUninit<Authority>>,
    ) -> Confirmation {
        if !unsafe { coffee_usb_ota_poc_runtime_release_matches(command, embedded) } {
            return Confirmation::Reject;
        }
        unsafe { coffee_usb_ota_poc_confirm(record, embedded, out) }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn coffee_usb_ota_poc_crc32(record: Option<&Authority>) -> u32 {
        record.map_or(0, Authority::crc)
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn coffee_usb_ota_poc_seal(record: Option<&mut Authority>) {
        if let Some(r) = record {
            r.seal();
        }
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn coffee_usb_ota_poc_prepare_activation(
        record: Option<&mut Authority>,
    ) -> bool {
        record.is_some_and(|r| valid_authority(r) && r.state == READY && r.advance(PENDING))
    }
}
