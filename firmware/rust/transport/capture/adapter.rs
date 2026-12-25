//! Workspace cursor output and host comparison entry points. Initialize
//! each large batch in the caller's storage before taking the ring lock.
#[cfg(not(target_arch = "xtensa"))]
use super::{BATCH, Event, EventRing, Record};
use super::{Batch, subscription};
use core::mem::MaybeUninit;

#[unsafe(no_mangle)]
pub extern "C" fn coffee_subscription_next(
    batch: Option<&Batch>,
    filter: Option<&subscription::Filter>,
    baseline: Option<&mut subscription::Baseline>,
    cursor: Option<&mut subscription::Cursor>,
    item: Option<&mut MaybeUninit<subscription::Item>>,
) -> i32 {
    let (Some(batch), Some(filter), Some(baseline), Some(cursor), Some(out)) =
        (batch, filter, baseline, cursor, item)
    else {
        return -1;
    };
    match cursor.next(batch, filter, baseline) {
        Ok(Some(event)) => {
            out.write(event);
            1
        }
        Ok(None) => 0,
        Err(()) => -1,
    }
}

// The device has one boot-lifetime ring. Standalone parity and replay
// witnesses also exercise exhaustion and independent cursors directly.
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub extern "C" fn coffee_machine_event_ring_push(
    ring: Option<&mut EventRing>,
    event: Option<&Event>,
) -> bool {
    ring.is_some_and(|r| r.push(event))
}

impl Batch {
    pub(super) fn clear(out: &mut MaybeUninit<Batch>) -> &mut Batch {
        // SAFETY: all fields, including every inactive record, are integers.
        unsafe {
            out.as_mut_ptr().write_bytes(0, 1);
            out.assume_init_mut()
        }
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub extern "C" fn coffee_machine_event_ring_read(
    ring: Option<&EventRing>,
    after: u32,
    limit: u8,
    batch: Option<&mut MaybeUninit<Batch>>,
) -> bool {
    let (Some(r), Some(batch)) = (ring, batch.filter(|_| limit <= BATCH)) else {
        return false;
    };
    r.read(after, limit, Batch::clear(batch));
    true
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_capture_record_jsonl(
    record: Option<&Record>,
    runtime: *const u8,
    profile: *const u8,
    firmware: *const u8,
    transport: *const u8,
    line: *mut MaybeUninit<u8>,
    capacity: usize,
) -> usize {
    let Some(r) = record else {
        return 0;
    };
    if line.is_null() || capacity > isize::MAX as usize {
        return 0;
    }
    let mut fields = [&[][..]; 4];
    for (out, ptr) in fields
        .iter_mut()
        .zip([runtime, profile, firmware, transport])
    {
        if ptr.is_null() {
            return 0;
        }
        *out = unsafe { core::ffi::CStr::from_ptr(ptr.cast()) }.to_bytes();
    }
    r.jsonl(fields, unsafe {
        core::slice::from_raw_parts_mut(line, capacity)
    })
    .unwrap_or_default()
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_debug_json(
    page: &crate::snapshots::DebugPage,
    id: &[u8; 33],
    offset: u32,
    dest: *mut MaybeUninit<u8>,
    capacity: usize,
) -> usize {
    if dest.is_null() || capacity > isize::MAX as usize {
        return 0;
    }
    // The query owner reserves an exclusive output region separate from its inputs.
    page.json(id, offset, unsafe {
        core::slice::from_raw_parts_mut(dest, capacity)
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod storage_tests {
    use super::*;
    #[test]
    fn debug_records_respect_capacity() {
        let mut page = crate::snapshots::DebugPage::EMPTY;
        page.count = 1;
        page.next_offset = 8;
        page.eof = 1;
        page.records[0].sequence = u64::MAX;
        page.records[0].at_us = 987654;
        page.records[0].kind = 2;
        page.records[0].format_version = 1;
        page.records[0].payload_length = 2;
        page.records[0].payload[..2].copy_from_slice(&[0x0f, 0xae]);
        let mut id = [0; 33];
        id[..2].copy_from_slice(b"id");
        let value = br#"{"shot_id":"id","offset":7,"next_offset":8,"eof":true,"records":[{"sequence":18446744073709551615,"at_us":987654,"kind":2,"version":1,"payload_hex":"0fae"}]}"#;
        for cap in 0..=value.len() + 1 {
            let mut out = [0x55_u8; 256];
            let size = unsafe { coffee_debug_json(&page, &id, 7, out.as_mut_ptr().cast(), cap) };
            assert!(out[cap..].iter().all(|&b| b == 0x55));
            if cap <= value.len() {
                assert_eq!(size, 0);
            } else {
                assert_eq!(size, value.len());
                assert_eq!(&out[..size], value);
                assert_eq!(out[size], 0);
            }
        }
    }
}
