//! Only the VM port accesses the profile slot. It holds the GIL during
//! each call. The RTOS collects task status without calling the VM.
pub(super) use crate::client_adapter::workspace::clock;
use crate::{cpu::Profiler, snapshots::CpuReport};
use core::{cell::UnsafeCell, ffi::c_void, ptr::NonNull};

pub(super) fn client() -> crate::client::Id {
    crate::client_adapter::workspace::locked(|c| c.snapshot())
}

unsafe extern "C" {
    fn coffee_cpu_allocate(capacity: u32) -> Option<NonNull<c_void>>;
    fn coffee_cpu_collect(rows: NonNull<c_void>, capacity: u32, report: &mut CpuReport) -> bool;
    fn coffee_cpu_task_number(rows: NonNull<c_void>, index: u32) -> u32;
}

pub(super) struct Rows {
    data: NonNull<c_void>,
    capacity: u32,
    initialized: u32,
}

impl Rows {
    pub(super) fn allocate(capacity: u32) -> Option<Self> {
        Some(Self {
            data: unsafe { coffee_cpu_allocate(capacity) }?,
            capacity,
            initialized: 0,
        })
    }

    pub(super) fn collect(&mut self, out: &mut CpuReport) -> bool {
        // SAFETY: this machine-lifetime allocation has capacity RTOS rows.
        // No previous sample is on loan when the owner permits a write.
        let ok = unsafe { coffee_cpu_collect(self.data, self.capacity, out) }
            && out.task_count <= self.capacity;
        self.initialized = if ok { out.task_count } else { 0 };
        ok
    }

    pub(super) fn tasks(&self) -> impl Iterator<Item = u32> + '_ {
        // SAFETY: collection validated the count, borrowing prevents reuse.
        (0..self.initialized).map(|i| unsafe { coffee_cpu_task_number(self.data, i) })
    }
}

struct Slot(UnsafeCell<Profiler>);
// SAFETY: VM calls are serialized by the GIL. No Python execution, VM
// allocation or GIL handoff occurs during a borrow of the owner.
unsafe impl Sync for Slot {}
static PROFILE: Slot = Slot(UnsafeCell::new(Profiler::EMPTY));

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_cpu_role(role: u8, task: u32) -> bool {
    unsafe { (*PROFILE.0.get()).bind(role, task) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_cpu_snapshot(out: &mut CpuReport) -> *const c_void {
    // The returned pointer is to a detached driver array. The binding
    // releases it on normal completion and on a boxing exception.
    unsafe { (*PROFILE.0.get()).snapshot(out) }
        .map_or(core::ptr::null(), |rows| rows.data.as_ptr().cast_const())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_cpu_release() {
    unsafe { (*PROFILE.0.get()).release() }
}

// SAFETY: the previous interpreter and its pending calls cannot resume.
pub(super) unsafe fn reset() {
    unsafe { (*PROFILE.0.get()).reset() }
}
