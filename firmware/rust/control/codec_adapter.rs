//! Synchronous VM codec calls. Input buffers expire on return. No parse
//! retains a pointer, allocates, invokes the VM or accesses a live port.
use super::codec::{self, COUNT};
use core::{mem::MaybeUninit, ptr, slice};

const MAX: usize = 64;

// SAFETY: the provider guarantees len initialized bytes for this call.
// Reject overlong input before even constructing a slice.
unsafe fn read<T>(data: *const u8, len: usize, op: impl FnOnce(&[u8]) -> T) -> Option<T> {
    if data.is_null() || len > MAX {
        return None;
    }
    Some(op(unsafe { slice::from_raw_parts(data, len) }))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_builtin_frame_validate(id: u32, data: *const u8, len: usize) -> bool {
    let Some(frame) = codec::frame(id) else {
        return false;
    };
    unsafe { read(data, len, |bytes| frame.accepts(bytes)) }.unwrap_or(false)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_builtin_frame_repair(id: u32, data: *mut u8, len: usize) -> bool {
    let Some(frame) = codec::frame(id) else {
        return false;
    };
    if data.is_null() || len != usize::from(frame.length) {
        return false;
    }
    // SAFETY: the native caller owns a buffer of exactly this frame's
    // length. Only the checksum slot may still be uninitialized.
    unsafe {
        data.add(usize::from(frame.checksum_offset)).write(0);
        frame.repair(slice::from_raw_parts_mut(data, len));
    }
    true
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_builtin_frame_make(
    id: u32,
    data: *const u8,
    len: usize,
    out: *mut u8,
) -> bool {
    let Some(frame) = codec::frame(id) else {
        return false;
    };
    if out.is_null() {
        return false;
    }
    let mut buffer = [0; MAX];
    let Some(output) = buffer.get_mut(..usize::from(frame.length)) else {
        return false;
    };
    if unsafe { read(data, len, |bytes| codec::make(frame, bytes, output)) } != Some(true) {
        return false;
    }
    // SAFETY: the caller provides frame.length writable bytes. The local
    // copy is disjoint even if the caller reuses the input buffer.
    unsafe { ptr::copy_nonoverlapping(output.as_ptr(), out, output.len()) };
    true
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_builtin_frame_decode_with_sensor_adc(
    id: u32,
    data: *const u8,
    len: usize,
    values: Option<&mut MaybeUninit<[i32; COUNT]>>,
    mask: Option<&mut MaybeUninit<u32>>,
    adc: Option<&mut MaybeUninit<i32>>,
) -> bool {
    let (Some(values), Some(mask)) = (values, mask) else {
        return false;
    };
    let mut fields = [0; COUNT];
    let Some((bits, reading)) =
        unsafe { read(data, len, |bytes| codec::decode(id, bytes, &mut fields)) }.flatten()
    else {
        return false;
    };
    values.write(fields);
    mask.write(bits);
    if let Some(adc) = adc {
        adc.write(reading);
    }
    true
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_builtin_signal_decode(
    id: u32,
    data: *const u8,
    len: usize,
    out: Option<&mut MaybeUninit<i32>>,
) -> bool {
    let (Some(field), Some(out)) = (codec::signal(id), out) else {
        return false;
    };
    let Some(value) = unsafe { read(data, len, |bytes| field.read(bytes)) }.flatten() else {
        return false;
    };
    out.write(value);
    true
}

#[unsafe(no_mangle)]
extern "C" fn coffee_builtin_signal_encode(
    id: u32,
    value: i32,
    offset: Option<&mut MaybeUninit<u8>>,
    mask: Option<&mut MaybeUninit<u8>>,
    bits: Option<&mut MaybeUninit<u8>>,
) -> bool {
    let (Some(offset), Some(mask), Some(bits)) = (offset, mask, bits) else {
        return false;
    };
    let Some((position, field, encoded)) = codec::signal(id).and_then(|s| s.encode(value)) else {
        return false;
    };
    offset.write(position);
    mask.write(field);
    bits.write(encoded);
    true
}
