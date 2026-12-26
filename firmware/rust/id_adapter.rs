//! Synchronous copies from C bindings. A borrowed string may end before
//! the fixed-width shot ID. Never read beyond the first terminating byte.

pub(crate) unsafe fn shot_id(ptr: *const u8) -> Option<[u8; 33]> {
    if ptr.is_null() {
        return None;
    }
    let mut id = [0; 33];
    for (i, dst) in id.iter_mut().enumerate() {
        let byte = unsafe { *ptr.add(i) };
        if byte == 0 {
            return (i != 0).then_some(id);
        }
        *dst = byte;
    }
    None
}

pub(crate) unsafe fn optional_shot_id(ptr: *const u8) -> Option<[u8; 33]> {
    if ptr.is_null() || unsafe { *ptr } == 0 {
        Some([0; 33])
    } else {
        unsafe { shot_id(ptr) }
    }
}

// The VM supplies the full immutable string and an exclusive native field.
// Neither crosses a callback and the field is initialized only on success.
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_vm_copy_text(
    destination: *mut u8,
    capacity: usize,
    source: *const u8,
    len: usize,
    kind: u8,
) -> bool {
    use crate::client::Text;
    let format = match kind {
        0 => Text::Token,
        1 => Text::Revision,
        2 => Text::Update,
        3 => Text::Capture,
        4 => Text::Shot,
        5 => Text::Notes,
        _ => return false,
    };
    if len >= capacity || destination.is_null() || (len != 0 && source.is_null()) {
        return false;
    }
    let value = if len == 0 {
        &[]
    } else {
        // SAFETY: the string remains rooted under the GIL throughout this call.
        unsafe { core::slice::from_raw_parts(source, len) }
    };
    if !format.accepts(value) {
        return false;
    }
    // SAFETY: the separate native output has capacity bytes including
    // room for the terminator. Do not borrow uninitialized C storage.
    unsafe {
        destination.copy_from_nonoverlapping(value.as_ptr(), len);
        destination.add(len).write_bytes(0, capacity - len);
    }
    true
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_vm_timestamp(source: *const u8, len: usize) -> i64 {
    use crate::client::{TimestampError, timestamp};
    if source.is_null() || len > 19 {
        return -1;
    }
    // SAFETY: the VM passes the entire rooted string for this call only.
    match timestamp(unsafe { core::slice::from_raw_parts(source, len) }) {
        Ok(value) => value,
        Err(TimestampError::Range) => -1,
        Err(TimestampError::Digits) => -2,
    }
}
