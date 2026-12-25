//! The data-plane lock protects rotation and touch publication.
//! Return only detached copies. No driver call may overlap a loan.
#[cfg(not(target_arch = "xtensa"))]
use super::rotation::View;
use super::rotation::{Disposition, Rotation, Token};
use super::touch::History;
use crate::snapshots::{TouchBatch, TouchEvent};
use core::{cell::UnsafeCell, mem::MaybeUninit};

struct State(UnsafeCell<Rotation>);
// SAFETY: all access is serialized by the same data-plane lock.
unsafe impl Sync for State {}
static STATE: State = State(UnsafeCell::new(Rotation::NEW));

unsafe fn locked<T>(f: impl FnOnce(&mut Rotation) -> T) -> T {
    f(unsafe { &mut *STATE.0.get() })
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_panel_power(awake: bool) {
    super::handoff::presented(awake);
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_take_button() -> bool {
    super::handoff::take_button()
}

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
#[inline(never)]
pub(super) fn geometry() -> super::rotation::Geometry {
    // SAFETY: layout, capture and touch all read the same applied geometry.
    super::presentation_adapter::with_lock(|| unsafe { locked(|state| state.snapshot().geometry) })
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_rotation_read_locked(out: &mut MaybeUninit<View>) {
    out.write(unsafe { locked(|state| state.snapshot()) });
}
#[cfg_attr(not(target_arch = "xtensa"), unsafe(no_mangle))]
unsafe extern "C" fn coffee_rotation_init_locked(rotation: u8, started: bool) -> bool {
    unsafe { locked(|state| state.initialize(rotation, started, super::panel_ready())) }
}
#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
pub(super) fn initial() -> u8 {
    super::presentation_adapter::locked(|_| unsafe {
        locked(|state| state.snapshot().requested.rotation)
    })
}

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
#[inline(never)]
pub(super) fn open(rotation: u8, width: i32, height: i32) -> bool {
    super::presentation_adapter::locked(|_| unsafe {
        locked(|state| state.opened(rotation, width, height))
    })
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_rotation_open_locked(rotation: u8, width: i32, height: i32) -> bool {
    unsafe { locked(|state| state.opened(rotation, width, height)) }
}
#[unsafe(no_mangle)]
#[inline(never)]
unsafe extern "C" fn coffee_rotation_request_locked(rotation: u8, started: bool) -> Disposition {
    unsafe {
        locked(|state| {
            let accepted = state.request(rotation, started);
            state.disposition(accepted)
        })
    }
}
#[unsafe(no_mangle)]
#[inline(never)]
unsafe extern "C" fn coffee_rotation_poll_locked() -> u8 {
    unsafe { locked(Rotation::poll) }
}
#[unsafe(no_mangle)]
#[inline(never)]
unsafe extern "C" fn coffee_rotation_begin_locked(token: &Token, touch: bool) -> bool {
    unsafe { locked(|state| state.begin(*token, touch)) }
}
#[unsafe(no_mangle)]
#[inline(never)]
unsafe extern "C" fn coffee_rotation_complete_locked(
    token: &Token,
    succeeded: bool,
    generation: &mut MaybeUninit<u32>,
) -> Disposition {
    let disposition = unsafe {
        locked(|state| {
            let completed = state.complete(*token, succeeded);
            generation.write(state.snapshot().geometry.generation);
            state.disposition(completed)
        })
    };
    if disposition != Disposition::Rejected && succeeded {
        // Preserve the cursor and loss counter across geometry changes.
        unsafe { &mut *HISTORY.0.get() }.discard();
        unsafe { super::presentation_adapter::invalidate_locked() };
    }
    disposition
}

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
mod panel {
    use super::*;
    use crate::display::presentation_adapter::with_lock;
    use core::{
        ffi::c_void,
        ptr,
        sync::atomic::{AtomicPtr, Ordering},
    };

    // Startup publishes only a successful creation. There is no teardown:
    // this task survives all workspace restarts. The release/acquire pair
    // publishes the handle before either display or client can notify it.
    static TASK: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

    pub(crate) fn install_touch(task: *mut c_void) {
        TASK.store(task, Ordering::Release);
    }

    #[cfg(not(target_arch = "xtensa"))]
    #[unsafe(no_mangle)]
    extern "C" fn coffee_test_install_touch(task: *mut c_void) {
        install_touch(task);
    }

    pub(super) fn available() -> bool {
        !TASK.load(Ordering::Acquire).is_null()
    }

    fn signal(result: Disposition) {
        if result == Disposition::Notify {
            let task = TASK.load(Ordering::Acquire);
            if !task.is_null() {
                unsafe extern "C" {
                    fn coffee_touch_signal(handle: *mut c_void);
                }
                // SAFETY: the boot task remains live after unlocking.
                unsafe { coffee_touch_signal(task) };
            }
        }
    }

    use crate::display::presentation_adapter::started;

    #[unsafe(no_mangle)]
    extern "C" fn coffee_data_plane_display_rotation_initialize(rotation: u8) -> bool {
        with_lock(|| unsafe { coffee_rotation_init_locked(rotation, started()) })
    }

    #[unsafe(no_mangle)]
    extern "C" fn coffee_data_plane_display_rotation_request(rotation: u8) -> bool {
        let result = with_lock(|| unsafe { coffee_rotation_request_locked(rotation, started()) });
        signal(result);
        result != Disposition::Rejected
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn coffee_data_plane_touch_events(
        after: u32,
        limit: u8,
        out: Option<&mut MaybeUninit<TouchBatch>>,
    ) -> bool {
        with_lock(|| unsafe { coffee_touch_read_locked(available(), after, limit, out) })
    }

    pub(in crate::display) fn poll() -> u8 {
        with_lock(|| unsafe { coffee_rotation_poll_locked() })
    }

    pub(in crate::display) fn store(event: &TouchEvent) -> bool {
        with_lock(|| unsafe { coffee_touch_store_locked(event) })
    }

    #[cfg(not(target_arch = "xtensa"))]
    #[unsafe(no_mangle)]
    extern "C" fn coffee_test_touch_commit(event: &TouchEvent) {
        super::super::touch::commit(event)
    }

    pub(in crate::display) fn inspect() -> (View, bool) {
        with_lock(|| unsafe { (locked(|state| state.snapshot()), available()) })
    }

    pub(in crate::display) fn begin(token: Token) -> Option<u8> {
        with_lock(|| unsafe {
            coffee_rotation_begin_locked(&token, available())
                .then(|| locked(|state| state.snapshot().geometry.rotation))
        })
    }

    pub(in crate::display) fn finish(token: Token, succeeded: bool) -> Option<u32> {
        let mut generation = MaybeUninit::uninit();
        let result = with_lock(|| unsafe {
            coffee_rotation_complete_locked(&token, succeeded, &mut generation)
        });
        signal(result);
        // Completion writes the applied generation on every path.
        (result != Disposition::Rejected).then(|| unsafe { generation.assume_init() })
    }
}
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) use panel::install_touch;
#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
pub(super) use panel::{begin, finish, inspect, poll, store};

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_touch_task(driver: &super::touch::Driver) {
    super::touch::run(driver);
}

struct Events(UnsafeCell<History>);
// SAFETY: the same lock serializes geometry, startup, sampling and reads.
// The private history has no addressable C representation.
unsafe impl Sync for Events {}
static HISTORY: Events = Events(UnsafeCell::new(History::NEW));

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) unsafe fn reset_touch_locked() {
    unsafe { &mut *HISTORY.0.get() }.reset();
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) unsafe fn overwritten_locked() -> u32 {
    unsafe { &*HISTORY.0.get() }.overwritten
}

#[unsafe(no_mangle)]
#[inline(never)]
unsafe extern "C" fn coffee_touch_store_locked(event: &TouchEvent) -> bool {
    let geometry = unsafe { locked(|state| state.snapshot().geometry) };
    unsafe { &mut *HISTORY.0.get() }.push(event, geometry)
}

#[unsafe(no_mangle)]
#[inline(never)]
unsafe extern "C" fn coffee_touch_read_locked(
    available: bool,
    after: u32,
    limit: u8,
    out: Option<&mut MaybeUninit<TouchBatch>>,
) -> bool {
    let Some(out) = out.filter(|_| available && (1..=super::touch::BATCH_MAX).contains(&limit))
    else {
        return false;
    };
    let geometry = unsafe { locked(|state| state.snapshot().geometry) };
    // All fields are fixed-width integers. Initialize in caller storage
    // without materializing a batch on the workspace stack.
    unsafe {
        out.as_mut_ptr().write_bytes(0, 1);
        (&*HISTORY.0.get()).read(after, limit, geometry, out.assume_init_mut())
    }
}

pub(super) unsafe fn status_locked(out: &mut crate::snapshots::DataPlaneStatus) {
    #[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
    {
        out.touch_input_available = panel::available().into();
    }
    unsafe { locked(|state| state.status(out)) }
}

#[cfg_attr(
    not(target_arch = "xtensa"),
    unsafe(export_name = "coffee_rotation_machine_locked")
)]
pub(crate) unsafe extern "C" fn rotation_machine_locked(
    out: &mut crate::snapshots::MachineSnapshot,
) {
    unsafe { locked(|state| state.machine(out)) }
}
