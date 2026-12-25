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
