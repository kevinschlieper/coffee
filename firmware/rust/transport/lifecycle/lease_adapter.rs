//! The supervisor may roll back either semaphore only before the
//! directional task exists. Successful launch makes both permanent.
use super::*;
use core::{
    ffi::c_void,
    ptr::{NonNull, null_mut},
    sync::atomic::{AtomicPtr, Ordering},
};

type Handle = NonNull<c_void>;
struct Gate(AtomicPtr<c_void>);
struct Pair {
    start: Gate,
    done: Gate,
}
static GATES: [Pair; 2] = [const {
    Pair {
        start: Gate(AtomicPtr::new(null_mut())),
        done: Gate(AtomicPtr::new(null_mut())),
    }
}; 2];

unsafe extern "C" {
    fn coffee_uart_binary() -> Option<Handle>;
    fn coffee_uart_drop_binary(gate: Handle);
    fn coffee_uart_give(gate: Handle) -> bool;
    fn coffee_uart_take(gate: Handle, ms: u32) -> bool;
    fn idf_create_worker(port: u32) -> bool;
}

impl Gate {
    // The supervisor alone installs and releases provisional handles.
    fn reserve(&self) -> bool {
        let Some(gate) = (unsafe { coffee_uart_binary() }) else {
            return false;
        };
        self.0.store(gate.as_ptr(), Ordering::Release);
        true
    }
    fn release(&self) -> bool {
        let Some(gate) = NonNull::new(self.0.swap(null_mut(), Ordering::AcqRel)) else {
            return false;
        };
        // SAFETY: the owner rolls back only an unstarted worker.
        unsafe { coffee_uart_drop_binary(gate) };
        true
    }
    fn handle(&self) -> Option<Handle> {
        NonNull::new(self.0.load(Ordering::Acquire))
    }
    fn take(&self, ms: u32) -> bool {
        self.handle()
            .is_some_and(|gate| unsafe { coffee_uart_take(gate, ms) })
    }
    fn give(&self) -> bool {
        self.handle()
            .is_some_and(|gate| unsafe { coffee_uart_give(gate) })
    }
}

pub(super) fn supervisor(op: u8, port: u32, ms: u32) -> Option<i32> {
    let pair = GATES.get(port as usize)?;
    let success = match op {
        ALLOC_START => pair.start.reserve(),
        ALLOC_DONE => pair.done.reserve(),
        FREE_START => pair.start.release(),
        FREE_DONE => pair.done.release(),
        // Both stores precede creation. An immediate worker preemption
        // is allowed to block on the published start semaphore.
        SPAWN_WORKER => unsafe { idf_create_worker(port) },
        GRANT_WORKER => pair.start.give(),
        JOIN_WORKER => pair.done.take(ms),
        _ => return None,
    };
    Some(if success { OK } else { -1 })
}

pub(in crate::transport) fn start(port: usize) -> bool {
    let Some(pair) = GATES.get(port) else {
        return false;
    };
    // A finite host schedule ends at its last blocked lease.
    #[cfg(not(target_arch = "xtensa"))]
    return pair.start.take(u32::MAX);
    #[cfg(target_arch = "xtensa")]
    loop {
        if pair.start.take(u32::MAX) {
            return true;
        }
    }
}

pub(in crate::transport) fn finish(port: usize) -> bool {
    GATES.get(port).is_some_and(|pair| pair.done.give())
}
