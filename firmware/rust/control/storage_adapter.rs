//! One control core per machine. Boot allocates the plan banks and
//! framers in PSRAM once. The request ledger stays in internal memory.
//! UART retries reset their contents without replacing either allocation.
use super::{Core, RequestLedger};
use core::{
    cell::UnsafeCell,
    ptr::null_mut,
    sync::atomic::{AtomicPtr, Ordering},
};

static CORE: AtomicPtr<Core> = AtomicPtr::new(null_mut());
// Boot publishes one permanent mutex for control admission, generated
// commands and both forwarding workers. A failed boot may reuse it.
static MUTEX: BootMutex = BootMutex::new();

pub(crate) struct BootMutex(AtomicPtr<core::ffi::c_void>);
impl BootMutex {
    pub(crate) const fn new() -> Self {
        Self(AtomicPtr::new(null_mut()))
    }
    #[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
    #[inline(always)]
    pub(crate) fn install(&self) -> bool {
        unsafe extern "C" {
            fn coffee_uart_mutex() -> *mut core::ffi::c_void;
        }
        if self.handle().is_some() {
            return true;
        }
        // SAFETY: the boot reservation allows only one installer.
        let mutex = unsafe { coffee_uart_mutex() };
        self.0.store(mutex, Ordering::Release);
        !mutex.is_null()
    }
    #[cfg(any(target_arch = "xtensa", feature = "signal-host"))]
    pub(crate) fn handle(&self) -> Option<core::ptr::NonNull<core::ffi::c_void>> {
        core::ptr::NonNull::new(self.0.load(Ordering::Acquire))
    }
    #[cfg(not(target_arch = "xtensa"))]
    pub(crate) unsafe fn fixture(&self, handle: *mut core::ffi::c_void) {
        self.0.store(handle, Ordering::Release);
    }
}

#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
#[inline(always)]
pub(crate) fn install_mutex() -> bool {
    MUTEX.install()
}

#[cfg(any(target_arch = "xtensa", feature = "signal-host"))]
pub(super) fn mutex() -> Option<core::ptr::NonNull<core::ffi::c_void>> {
    MUTEX.handle()
}

struct Ledger(UnsafeCell<RequestLedger>);
// SAFETY: the control mutex protects both destinations, including reads.
unsafe impl Sync for Ledger {}
// SAFETY: a ledger contains only bytes, booleans and integer counters.
// Zero means an empty ledger with no session.
static LEDGER: Ledger = Ledger(UnsafeCell::new(unsafe { core::mem::zeroed() }));

#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
pub(crate) fn allocate() -> bool {
    unsafe extern "C" {
        fn coffee_uart_core_storage(bytes: usize) -> *mut core::ffi::c_void;
    }
    if !CORE.load(Ordering::Acquire).is_null() {
        return true;
    }
    // SAFETY: the boot reservation admits a single creator. calloc
    // returns suitably aligned, zero-filled storage or null. Core uses
    // the same all-zero idle representation as Reset::clear. No task
    // can start until publication and all mutex installations succeed.
    let p = unsafe { coffee_uart_core_storage(size_of::<Core>()) }.cast::<Core>();
    if p.is_null() {
        return false;
    }
    CORE.store(p, Ordering::Release);
    true
}

/// The caller must own the nonrecursive control mutex. The closure
/// cannot lend either object to its caller. Publish only after it has
/// returned and before the mutex can pass to another command or worker.
#[inline(always)]
pub(crate) unsafe fn apply<T>(
    #[cfg(not(target_arch = "xtensa"))] lock: impl FnMut(bool),
    action: impl FnOnce(&mut Core, &mut RequestLedger) -> (T, bool),
) -> Option<T> {
    let core = unsafe { CORE.load(Ordering::Acquire).as_mut() }?;
    let (result, publish) = action(core, unsafe { &mut *LEDGER.0.get() });
    if publish {
        unsafe {
            crate::transport::receipt_adapter::publish_routes(
                core,
                #[cfg(not(target_arch = "xtensa"))]
                lock,
            )
        };
    }
    Some(result)
}

#[cfg(not(target_arch = "xtensa"))]
#[path = "../../../tools/native_transport/control_fixture.rs"]
mod fixture;
