//! Only the startup journal touches these slots. The private semaphore
//! leases its scratch to one checkpoint at a time. Workers never take it.
use crate::startup::{self, Stage, Writer};
use core::{
    cell::UnsafeCell,
    ffi::{CStr, c_char, c_void},
    mem::MaybeUninit,
    ptr::{self, NonNull},
    sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering},
};
mod nvs;
pub(super) use nvs::Journal;
#[cfg(all(feature = "startup-host", not(feature = "machine-host")))]
mod test;

unsafe extern "C" {
    safe fn coffee_diagnostic_create() -> *mut c_void;
    fn coffee_diagnostic_take(mutex: NonNull<c_void>) -> bool;
    fn coffee_diagnostic_give(mutex: NonNull<c_void>);
    #[link_name = "coffee_diagnostic_stack"]
    pub(super) safe fn stack() -> u32;
    #[link_name = "coffee_diagnostic_heap"]
    pub(super) safe fn heap(out: &mut [u32; 4]);
    #[link_name = "esp_reset_reason"]
    pub(super) safe fn reset() -> u32;
    #[link_name = "coffee_diagnostic_clock"]
    pub(super) safe fn now() -> u64;
    static coffee_firmware_version: c_char;
    static coffee_release_payload_id: c_char;
    safe fn coffee_ota_watchdog_trial_active() -> bool;
    fn coffee_panic_record_candidate_snapshot(
        expected: *const c_char,
        transaction: *mut c_char,
        capacity: usize,
        generation: &mut u32,
        slot: &mut u8,
    ) -> bool;
}

pub(super) fn version() -> &'static CStr {
    // SAFETY: Both build identities are immutable NUL-terminated arrays.
    unsafe { CStr::from_ptr(&raw const coffee_firmware_version) }
}

pub(super) fn release() -> &'static CStr {
    unsafe { CStr::from_ptr(&raw const coffee_release_payload_id) }
}

pub(super) fn candidate(id: &[u8; 65]) -> Option<(u32, u8)> {
    let release = CStr::from_bytes_until_nul(id).ok()?;
    let mut generation = 0;
    let mut slot = u8::MAX;
    // SAFETY: the snapshot only compares the ID and fills these two outputs.
    (coffee_ota_watchdog_trial_active()
        && unsafe {
            coffee_panic_record_candidate_snapshot(
                release.as_ptr(),
                ptr::null_mut(),
                0,
                &mut generation,
                &mut slot,
            )
        })
    .then_some((generation, slot))
}

struct State(UnsafeCell<Writer>);
// SAFETY: MUTEX guards the only access to the private journal.
unsafe impl Sync for State {}
static STATE: State = State(UnsafeCell::new(Writer::EMPTY));
static CREATING: AtomicBool = AtomicBool::new(false);
static MUTEX: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

pub(super) fn writer<R>(create: bool, run: impl FnOnce(&mut Writer) -> R) -> Option<R> {
    let mut ptr = MUTEX.load(Ordering::Acquire);
    if ptr.is_null() && create && !CREATING.swap(true, Ordering::Acquire) {
        // Keep the claim after publication. A racing creator cannot
        // install another mutex, even if it read null before the swap.
        ptr = coffee_diagnostic_create();
        if ptr.is_null() {
            CREATING.store(false, Ordering::Release);
        } else {
            MUTEX.store(ptr, Ordering::Release);
        }
    }
    let mutex = NonNull::new(ptr)?;
    // SAFETY: published once and valid until reboot. The writer loan
    // ends before the semaphore is returned and cannot escape in R.
    if !unsafe { coffee_diagnostic_take(mutex) } {
        return None;
    }
    let result = run(unsafe { &mut *STATE.0.get() });
    unsafe { coffee_diagnostic_give(mutex) };
    Some(result)
}

// One boot creates one telemetry task (two stages), one touch task
// (two) and one display task (at most three, including early exit).
struct Slot {
    ready: AtomicBool,
    value: UnsafeCell<MaybeUninit<Stage<'static>>>,
}
// SAFETY: each index has a single publisher. Readers acquire ready
// before copying and a published slot is immutable until reboot.
unsafe impl Sync for Slot {}
const STAGES: usize = 2 + 2 + 3;
static SLOTS: [Slot; STAGES] = [const {
    Slot {
        ready: AtomicBool::new(false),
        value: UnsafeCell::new(MaybeUninit::uninit()),
    }
}; STAGES];
static NEXT: AtomicU32 = AtomicU32::new(0);

pub(super) fn publish(stage: Stage<'static>) {
    // Every failed exchange has consumed another one of the seven
    // positions. Saturate rather than wrapping into a published slot.
    let mut i = NEXT.load(Ordering::Relaxed);
    loop {
        if i >= STAGES as u32 {
            return;
        }
        match NEXT.compare_exchange(i, i + 1, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(next) => i = next,
        }
    }
    if let Some(slot) = SLOTS.get(i as usize) {
        unsafe {
            (*slot.value.get()).write(stage);
        }
        slot.ready.store(true, Ordering::Release);
    }
}

pub(super) fn published(index: usize) -> Option<Stage<'static>> {
    let slot = SLOTS.get(index)?;
    if !slot.ready.load(Ordering::Acquire) {
        return None;
    }
    Some(unsafe { (*slot.value.get()).assume_init_read() })
}

#[unsafe(no_mangle)]
extern "C" fn coffee_startup_diagnostics_begin_early() {
    startup::begin_at(c"mp_init_complete");
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_startup_diagnostics_compile_enter(filename: *const c_char) -> bool {
    // SAFETY: the VM holds the filename until return. It is compared
    // under the writer lease and never stored in the record.
    !filename.is_null() && startup::compile(unsafe { CStr::from_ptr(filename) }, true)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_startup_diagnostics_compile_return(filename: *const c_char) {
    if !filename.is_null() {
        startup::compile(unsafe { CStr::from_ptr(filename) }, false);
    }
}

#[unsafe(no_mangle)]
extern "C" fn coffee_startup_diagnostics_release_payload_cold() {
    startup::cold();
}

#[unsafe(no_mangle)]
extern "C" fn coffee_data_plane_startup_confirmed() {
    startup::confirmed();
}
