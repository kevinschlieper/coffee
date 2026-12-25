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

// The VM supplies the full immutable string and an exclusive native field.
// Neither crosses a callback and the field is initialized only on success.
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_vm_copy_identity(
    destination: *mut u8,
    capacity: usize,
    source: *const u8,
    len: usize,
    kind: u8,
) -> bool {
    use crate::client::Identity;
    let format = match kind {
        0 => Identity::Token,
        1 => Identity::Revision,
        2 => Identity::Update,
        _ => return false,
    };
    if len == 0 || len >= capacity || source.is_null() || destination.is_null() {
        return false;
    }
    // SAFETY: the string remains rooted under the GIL throughout this call.
    if !format.accepts(unsafe { core::slice::from_raw_parts(source, len) }) {
        return false;
    }
    // SAFETY: the separate native output has capacity bytes including
    // room for the terminator. Do not borrow uninitialized C storage.
    unsafe {
        destination.copy_from_nonoverlapping(source, len);
        destination.add(len).write_bytes(0, capacity - len);
    }
    true
}
