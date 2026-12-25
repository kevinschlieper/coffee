//! The platform treats each owned queue item as opaque bytes. No other
//! producer is permitted, and both endpoints use the same Rust layout.
use super::mail::Item;
use core::ptr;

unsafe extern "C" {
    fn coffee_telemetry_offer(item: *const (), depth: Option<&mut u32>) -> i32;
    #[link_name = "coffee_telemetry_depth"]
    pub(super) safe fn depth() -> i32;
}

#[unsafe(no_mangle)]
extern "C" fn coffee_telemetry_item_bytes() -> usize {
    size_of::<Item>()
}

pub(super) fn offer(item: &Item, depth: Option<&mut u32>) -> Option<bool> {
    // SAFETY: queue send copies exactly item_bytes synchronously. An
    // unpublished queue and a full queue have distinct loss semantics.
    match unsafe { coffee_telemetry_offer(ptr::from_ref(item).cast(), depth) } {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    }
}
