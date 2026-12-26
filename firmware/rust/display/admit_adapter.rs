//! Synchronous parser bindings. The parser holds the entire command buffer.
use super::admit::{self, op::MAX_COMMANDS};
use crate::snapshots::{Graph, UiCommand};

// SAFETY: the parser has checked the string type and passes its actual
// length. Borrow only for this call, before boxing or releasing the GIL.
unsafe fn with_name<T>(ptr: *const u8, len: usize, op: impl FnOnce(&[u8]) -> T) -> Option<T> {
    if ptr.is_null() {
        return None;
    }
    Some(op(unsafe { core::slice::from_raw_parts(ptr, len) }))
}

// All command storage belongs to the active parse reservation. A failed
// decode rejects the whole list before the panel can see any of it.
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_display_command(
    ptr: *const u8,
    len: usize,
    count: usize,
    command: &mut UiCommand,
) -> bool {
    unsafe { with_name(ptr, len, |name| admit::command(name, count, command)) }.unwrap_or(false)
}

#[unsafe(no_mangle)]
extern "C" fn coffee_display_text_size(size: f32) -> i16 {
    admit::text_size(size)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_display_field(ptr: *const u8, len: usize) -> u8 {
    unsafe { with_name(ptr, len, admit::binding) }.unwrap_or(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_display_ui_text_valid(
    ptr: *const u8,
    len: usize,
    capacity: usize,
) -> bool {
    unsafe { with_name(ptr, len, |value| admit::text(value, capacity)) }.unwrap_or(false)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_display_ui_font_name(
    ptr: *const u8,
    len: usize,
    out: Option<&mut core::mem::MaybeUninit<u8>>,
) -> bool {
    let Some(font) = unsafe { with_name(ptr, len, admit::font) }.flatten() else {
        return false;
    };
    let Some(out) = out else { return false };
    out.write(font);
    true
}

// The VM holds the parser loan. Both slots are initialized before
// decoding and each optional integer omitted by the caller is zero.
#[unsafe(no_mangle)]
extern "C" fn coffee_display_task_graph(
    command: &mut UiCommand,
    graph: &mut Graph,
    legacy: bool,
    values: &[i32; 9],
) -> bool {
    command.set_task_graph(graph, legacy, values)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_display_link(buffer: *mut UiCommand, count: usize) -> i32 {
    if buffer.is_null() || !(1..=MAX_COMMANDS).contains(&count) {
        return -1;
    }
    // SAFETY: the parser has exclusive access to count initialized records.
    let commands = unsafe { core::slice::from_raw_parts_mut(buffer, count) };
    admit::link(commands)
}

// The host also exercises primitive validation with arbitrary panel dimensions.
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_display_validate(
    buffer: *const UiCommand,
    count: usize,
    width: u16,
    height: u16,
    graph: bool,
) -> bool {
    if buffer.is_null() || !(1..=MAX_COMMANDS).contains(&count) {
        return false;
    }
    // SAFETY: the borrowed input cannot change during admission.
    let commands = unsafe { core::slice::from_raw_parts(buffer, count) };
    admit::valid(commands, width, height, graph)
}
