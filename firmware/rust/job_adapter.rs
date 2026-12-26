//! Sole raw boundary for PSRAM job payloads. A successful completion takes
//! the allocation from its producer. A rejected completion returns it to
//! that same caller. No borrowed view can survive the lock.
use super::jobs::Jobs;
#[cfg(any(feature = "jobs-host", feature = "queue-host", target_arch = "xtensa"))]
use crate::snapshots::Job;
use core::{cell::UnsafeCell, mem::MaybeUninit};

#[cfg(any(feature = "jobs-host", feature = "queue-host", target_arch = "xtensa"))]
use core::{
    ptr::{self, NonNull},
    slice,
};

struct Directory(UnsafeCell<Jobs>);
// SAFETY: all directory loans use the data-plane lock, including
// the request and telemetry adapters already holding it. No directory
// reference crosses allocation, release or unlock.
unsafe impl Sync for Directory {}
static RECEIPTS: Directory = Directory(UnsafeCell::new(Jobs::EMPTY));

unsafe fn locked<T>(f: impl FnOnce(&mut Jobs) -> T) -> T {
    f(unsafe { &mut *RECEIPTS.0.get() })
}

#[cfg(any(feature = "jobs-host", feature = "queue-host", target_arch = "xtensa"))]
pub(super) struct Block {
    data: NonNull<u8>,
    len: usize,
}
#[cfg(any(feature = "jobs-host", feature = "queue-host", target_arch = "xtensa"))]
impl Block {
    pub(super) fn copy_if_fits(&self, out: &mut [u8]) {
        if self.len <= out.len() {
            // The producer relinquished this PSRAM allocation on transfer.
            // The caller's exclusive output cannot overlap it.
            unsafe { ptr::copy_nonoverlapping(self.data.as_ptr(), out.as_mut_ptr(), self.len) }
        }
    }

    pub(super) fn bytes(&self) -> &[u8] {
        // Only a published block is readable. Its producer supplied exactly
        // this initialized prefix, and cannot modify or free it after transfer.
        unsafe { slice::from_raw_parts(self.data.as_ptr(), self.len) }
    }
}
#[cfg(any(feature = "jobs-host", feature = "queue-host", target_arch = "xtensa"))]
pub(crate) fn access<T>(f: impl FnOnce(&mut Jobs) -> T) -> T {
    unsafe extern "C" {
        fn coffee_slot_lock(enter: bool);
    }
    // SAFETY: synchronous directory access only. No driver, allocation
    // or fallible cleanup runs while a receipt or target is borrowed.
    unsafe { coffee_slot_lock(true) };
    let value = unsafe { locked(f) };
    unsafe { coffee_slot_lock(false) };
    value
}

#[cfg(all(feature = "jobs-host", not(target_arch = "xtensa")))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_job_counter(next: u32) {
    unsafe { locked(|jobs| jobs.set_counter(next)) }
}

// Update producers hold the same data-plane lock as the bindings. Release
// a replaced payload outside that lock, before entering the platform queue.
#[cfg(any(feature = "queue-host", target_arch = "xtensa"))]
pub(crate) unsafe fn reserve(kind: u8, state: u8) -> (u32, Option<NonNull<u8>>) {
    let (id, old) = unsafe { locked(|jobs| jobs.pending(kind, state)) };
    (id, old.map(|block| block.data))
}
#[cfg(any(feature = "queue-host", target_arch = "xtensa"))]
pub(crate) unsafe fn publish(id: u32, state: u8, error: Option<&[u8]>) {
    unsafe { locked(|jobs| jobs.status(id, state, error)) }
}

#[cfg(any(feature = "jobs-host", target_arch = "xtensa"))]
pub(super) mod payload;
#[cfg(any(feature = "jobs-host", feature = "queue-host", target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_data_plane_job(id: u32, out: Option<&mut MaybeUninit<Job>>) -> bool {
    let Some(out) = out else {
        return false;
    };
    unsafe {
        access(|jobs| {
            jobs.read(id, || {
                // Zero directly into caller-provided output, including padding.
                // Job contains only fixed-width scalars and byte arrays.
                out.as_mut_ptr().write_bytes(0, 1);
                out.assume_init_mut()
            })
        })
    }
}
#[cfg(any(feature = "jobs-host", feature = "queue-host", target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_data_plane_job_payload(
    id: u32,
    offset: u32,
    bytes: *mut u8,
    capacity: u16,
    len: *mut u16,
    total: *mut u16,
) -> bool {
    if id == 0
        || bytes.is_null()
        || len.is_null()
        || total.is_null()
        || capacity == 0
        || usize::from(capacity) > Job::EMPTY.bytes.len()
    {
        return false;
    }
    // The three exclusive outputs may be uninitialized on entry. Only the
    // requested prefix is writable, and the block stays pinned during copy.
    unsafe {
        len.write(0);
        total.write(0);
        access(|jobs| {
            let Some((page, size)) = jobs.page(id, offset, usize::from(capacity)) else {
                return false;
            };
            ptr::copy_nonoverlapping(page.as_ptr(), bytes, page.len());
            len.write(page.len() as u16);
            total.write(size);
            true
        })
    }
}

pub(crate) unsafe fn targets_locked() -> (f32, f32, bool) {
    unsafe { locked(|jobs| jobs.targets.snapshot()) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_target_read(
    brew: Option<&mut MaybeUninit<f32>>,
    steam: Option<&mut MaybeUninit<f32>>,
) -> bool {
    let (b, s, installed) = unsafe { targets_locked() };
    if let Some(brew) = brew {
        brew.write(b);
    }
    if let Some(steam) = steam {
        steam.write(s);
    }
    installed
}
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
unsafe extern "C" {
    #[link_name = "coffee_start_target"]
    pub(crate) safe fn read_legacy_target() -> i32;
}

#[cfg(feature = "machine-host")]
#[unsafe(no_mangle)]
extern "C" fn coffee_target_restore() -> *const core::ffi::c_char {
    crate::jobs::restore_target().as_ptr()
}

#[cfg(any(feature = "jobs-host", feature = "queue-host", target_arch = "xtensa"))]
fn profile(temperature: f32, steam: bool) -> bool {
    access(|jobs| {
        if jobs.targets.set(temperature, steam).is_none() {
            return false;
        }
        if steam {
            // SAFETY: the same lock protects this detached projection.
            unsafe {
                crate::machine_adapter::locked(|state| {
                    state.snapshot.steam_target_temperature_c = jobs.targets.snapshot().1;
                })
            };
        }
        true
    })
}

#[cfg(any(feature = "jobs-host", feature = "queue-host", target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_data_plane_set_target_profile(temperature: f32) -> bool {
    profile(temperature, false)
}

#[cfg(any(feature = "jobs-host", feature = "queue-host", target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_data_plane_set_steam_target_profile(temperature: f32) -> bool {
    profile(temperature, true)
}

#[cfg(any(feature = "machine-host", target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_data_plane_set_target(temperature: f32) -> u32 {
    let (id, old) = access(|jobs| {
        jobs.set_target(
            temperature,
            crate::boot_adapter::coffee_data_plane_started(),
        )
    });
    payload::release(old);
    id
}
