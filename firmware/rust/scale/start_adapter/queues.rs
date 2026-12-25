//! Only the launch owner can replace or withdraw these endpoints.
//! Consumers and producers wait for manager publication. At that
//! point both queues are permanent, even if controller setup fails.
use super::{AtomicPtr, Handle, Ordering, c_void, manager_ready};
use crate::snapshots::{RadioLink, RadioRequest};
use core::ptr::null_mut;

static CALLBACK: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static REQUEST: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

pub(super) fn publish(callback: Option<Handle>, request: Option<Handle>) {
    CALLBACK.store(
        callback.map_or(null_mut(), Handle::as_ptr),
        Ordering::Release,
    );
    REQUEST.store(
        request.map_or(null_mut(), Handle::as_ptr),
        Ordering::Release,
    );
}

fn endpoint(slot: &AtomicPtr<c_void>) -> Option<Handle> {
    if !manager_ready() {
        return None;
    }
    Handle::new(slot.load(Ordering::Acquire))
}

pub(in crate::scale) fn ready() -> bool {
    endpoint(&REQUEST).is_some()
}

unsafe extern "C" {
    fn coffee_scale_send_request_locked(queue: Handle, item: &RadioRequest) -> bool;
    fn coffee_scale_send_callback(queue: Handle, event: &RadioLink) -> bool;
}

pub(in crate::scale) fn send(item: &RadioRequest) -> bool {
    // SAFETY: the owner holds the reservation under owner_mux. The driver
    // copies one request without waiting, retaining it or entering Rust.
    endpoint(&REQUEST).is_some_and(|queue| unsafe { coffee_scale_send_request_locked(queue, item) })
}

pub(in crate::scale) fn callback(event: &RadioLink) -> bool {
    // SAFETY: a synchronous copy to the distinct callback queue. A lost
    // event never blocks the NimBLE host on the manager.
    endpoint(&CALLBACK).is_some_and(|queue| unsafe { coffee_scale_send_callback(queue, event) })
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
mod consumer {
    use super::*;
    unsafe extern "C" {
        fn coffee_scale_take_request(queue: Handle, peek: bool, out: &mut RadioRequest) -> bool;
        fn coffee_scale_take_callback(queue: Handle, out: &mut RadioLink) -> bool;
        fn coffee_scale_queue_depth(queue: Handle) -> i32;
    }

    pub(in crate::scale) fn request(peek: bool, out: &mut RadioRequest) -> bool {
        // SAFETY: only the manager reads this queue. A failed operation
        // leaves the turn intact, a successful one writes a whole item.
        endpoint(&REQUEST)
            .is_some_and(|queue| unsafe { coffee_scale_take_request(queue, peek, out) })
    }

    pub(in crate::scale) fn event(out: &mut RadioLink) -> bool {
        // SAFETY: same ownership as request, with the callback item type.
        endpoint(&CALLBACK).is_some_and(|queue| unsafe { coffee_scale_take_callback(queue, out) })
    }

    pub(in crate::scale) fn depth(include_requests: bool) -> i32 {
        // SAFETY: both queues have a fixed small capacity. The senders
        // wake the manager if an item arrives after the depth sample.
        let count =
            |slot| endpoint(slot).map_or(0, |queue| unsafe { coffee_scale_queue_depth(queue) });
        count(&CALLBACK) + if include_requests { count(&REQUEST) } else { 0 }
    }
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(in crate::scale) use consumer::{depth, event, request};

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_scale_queues(callback: Option<Handle>, request: Option<Handle>) {
    // The single-threaded platform fixtures supply their own static queues.
    publish(callback, request);
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_scale_queue(callback: bool) -> Option<Handle> {
    let slot = if callback { &CALLBACK } else { &REQUEST };
    Handle::new(slot.load(Ordering::Acquire))
}
