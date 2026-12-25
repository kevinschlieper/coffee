//! Platform leases and the two independent serialization domains.
//! The launch gate guards the persistent handles. owner_mux protects
//! detached diagnostic snapshots and the published queue endpoints.
use super::{
    lifecycle::discovery::Peer,
    lifecycle_adapter::manager,
    start::{self, Controller, Heap, Memory, Startup},
};
use core::{
    cell::UnsafeCell,
    ffi::c_void,
    ptr::NonNull,
    sync::atomic::{AtomicU32, Ordering},
};

type Handle = NonNull<c_void>;

unsafe extern "C" {
    fn coffee_scale_buffer(callback: bool) -> Option<Handle>;
    fn coffee_scale_free_buffer(bytes: Handle);
    fn coffee_scale_create_queue(callback: bool, bytes: Handle) -> Option<Handle>;
    fn coffee_scale_delete_queue(callback: bool, queue: Handle);
    fn coffee_scale_bind_queues(callback: Option<Handle>, request: Option<Handle>);
    fn coffee_scale_timer_create(out: &mut Option<Handle>) -> i32;
    fn coffee_scale_timer_arm(timer: Handle, us: u64) -> i32;
    fn coffee_scale_timer_stop(timer: Handle);
    safe fn coffee_scale_launch_manager() -> bool;
    #[link_name = "coffee_scale_signal_manager"]
    pub(super) safe fn signal();
    #[link_name = "coffee_scale_received_us"]
    pub(super) safe fn now() -> u64;
    fn coffee_scale_heap(kind: u8, out: &mut Heap);
}

struct Launch(UnsafeCell<Startup>);
// SAFETY: STARTING serializes all retries and is never waited on.
unsafe impl Sync for Launch {}
static LAUNCH: Launch = Launch(UnsafeCell::new(Startup::EMPTY));
static STARTING: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
extern "C" fn coffee_scale_start(no_memory: i32) {
    if STARTING.swap(1, Ordering::Acquire) == 0 {
        unsafe { &mut *LAUNCH.0.get() }.launch(no_memory);
        STARTING.store(0, Ordering::Release);
    }
}

#[unsafe(no_mangle)]
extern "C" fn coffee_scale_timeout(error: i32) {
    start::timeout(error);
}

pub(super) fn launch_manager(no_memory: i32) -> Result<(), i32> {
    coffee_scale_launch_manager().then_some(()).ok_or(no_memory)
}

struct Stats(UnsafeCell<Memory>);
// SAFETY: all access is under owner_mux, including the status binding.
unsafe impl Sync for Stats {}
static STATS: Stats = Stats(UnsafeCell::new(unsafe { core::mem::zeroed() }));

fn heap(kind: u8) -> Heap {
    let mut result = Heap::default();
    unsafe { coffee_scale_heap(kind, &mut result) };
    result
}

pub(super) fn memory() -> Memory {
    Memory {
        internal: heap(0),
        external: heap(1),
        ..Memory::default()
    }
}
pub(super) fn dma() -> Heap {
    heap(2)
}

pub(super) fn request(now: u64, memory: Memory) -> Option<Option<Peer>> {
    manager(|owner| {
        if !owner.request(now) {
            return None;
        }
        unsafe { STATS.0.get().write(memory) };
        Some(owner.search.selected())
    })
}

pub(super) fn publish(sample: Controller) {
    manager(|_| unsafe { (*STATS.0.get()).nimble = sample });
}

// SAFETY: caller holds owner_mux for this detached snapshot.
pub(super) unsafe fn stats() -> Memory {
    unsafe { *STATS.0.get() }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_memory_locked(out: &mut core::mem::MaybeUninit<Memory>) {
    out.write(unsafe { *STATS.0.get() });
}

struct Queue {
    callback: bool,
    queue: Handle,
    bytes: Handle,
}
impl Queue {
    pub(super) fn new(callback: bool) -> Option<Self> {
        let bytes = unsafe { coffee_scale_buffer(callback) }?;
        let Some(queue) = (unsafe { coffee_scale_create_queue(callback, bytes) }) else {
            unsafe { coffee_scale_free_buffer(bytes) };
            return None;
        };
        Some(Self {
            callback,
            queue,
            bytes,
        })
    }
}
impl Drop for Queue {
    fn drop(&mut self) {
        // The driver no longer exposes this queue when its storage returns.
        unsafe {
            coffee_scale_delete_queue(self.callback, self.queue);
            coffee_scale_free_buffer(self.bytes);
        }
    }
}

pub(super) struct Ports {
    _callback: Queue,
    _request: Queue,
}

impl Ports {
    pub(super) fn open() -> Option<Self> {
        let callback = Queue::new(true)?;
        let request = Queue::new(false)?;
        manager(|_| unsafe { coffee_scale_bind_queues(Some(callback.queue), Some(request.queue)) });
        Some(Self {
            _callback: callback,
            _request: request,
        })
    }
}

impl Drop for Ports {
    fn drop(&mut self) {
        // Withdraw both handles before either queue or backing array drops.
        manager(|_| unsafe { coffee_scale_bind_queues(None, None) });
    }
}

pub(super) struct Timer(Handle);
impl Timer {
    pub(super) fn create(no_memory: i32) -> Result<Self, i32> {
        let mut handle = None;
        let error = unsafe { coffee_scale_timer_create(&mut handle) };
        if error != 0 {
            return Err(error);
        }
        handle.map(Self).ok_or(no_memory)
    }
    pub(super) fn arm(&self, us: u64) -> Result<(), i32> {
        let error = unsafe { coffee_scale_timer_arm(self.0, us) };
        if error == 0 { Ok(()) } else { Err(error) }
    }
    pub(super) fn stop(&self) {
        unsafe { coffee_scale_timer_stop(self.0) };
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_controller_start(error: i32, init: extern "C" fn() -> i32) -> i32 {
    start::controller(error, || init())
}
