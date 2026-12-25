//! The data-plane lock protects rotation and touch publication.
//! Return only detached copies. No driver call may overlap a loan.
use super::rotation::{Disposition, Input, Sampling, Token, View};
use crate::snapshots::{TouchBatch, TouchEvent};
use core::{cell::UnsafeCell, mem::MaybeUninit};

struct State(UnsafeCell<Input>);
// SAFETY: all access is serialized by the same data-plane lock.
unsafe impl Sync for State {}
static STATE: State = State(UnsafeCell::new(Input::NEW));

// SAFETY: the caller holds the data-plane lock and has no other loan of Input.
unsafe fn borrowed<T>(f: impl FnOnce(&mut Input) -> T) -> T {
    f(unsafe { &mut *STATE.0.get() })
}

#[cfg(not(target_arch = "xtensa"))]
mod host;

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
fn locked<T>(f: impl FnOnce(&mut Input) -> T) -> T {
    super::presentation_adapter::with_lock(|| unsafe { borrowed(f) })
}

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
#[inline(never)]
pub(super) fn geometry() -> super::rotation::Geometry {
    locked(|input| input.rotation.snapshot().geometry)
}

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
pub(super) fn initial() -> u8 {
    locked(|input| input.rotation.snapshot().requested.rotation)
}

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
#[inline(never)]
pub(super) fn open(rotation: u8, width: i32, height: i32) -> bool {
    locked(|input| input.rotation.opened(rotation, width, height))
}

fn read(
    input: &Input,
    available: bool,
    after: u32,
    limit: u8,
    out: Option<&mut MaybeUninit<TouchBatch>>,
) -> bool {
    let Some(out) = out.filter(|_| available && (1..=super::touch::BATCH_MAX).contains(&limit))
    else {
        return false;
    };
    // SAFETY: the batch contains only integer fields. Initialize the
    // detached VM reply in place, without a second batch on the stack.
    unsafe {
        out.as_mut_ptr().write_bytes(0, 1);
        input.read(after, limit, out.assume_init_mut())
    }
}

// SAFETY: the data-plane lock spans the input transition and UI invalidation.
unsafe fn finish_locked(token: Token, succeeded: bool) -> (Disposition, u32) {
    let result = unsafe { borrowed(|input| input.finish(token, succeeded)) };
    if result.0 != Disposition::Rejected && succeeded {
        unsafe { super::presentation_adapter::invalidate_locked() };
    }
    result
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
        locked(|input| {
            input
                .rotation
                .initialize(rotation, started(), super::super::panel_ready())
        })
    }

    #[unsafe(no_mangle)]
    extern "C" fn coffee_data_plane_display_rotation_request(rotation: u8) -> bool {
        let result = locked(|input| input.request(rotation, started()));
        signal(result);
        result != Disposition::Rejected
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn coffee_data_plane_touch_events(
        after: u32,
        limit: u8,
        out: Option<&mut MaybeUninit<TouchBatch>>,
    ) -> bool {
        locked(|input| read(input, available(), after, limit, out))
    }

    pub(in crate::display) fn poll() -> Sampling {
        locked(|input| input.rotation.poll())
    }

    pub(in crate::display) fn store(event: &TouchEvent) -> bool {
        locked(|input| input.store(event))
    }

    #[cfg(not(target_arch = "xtensa"))]
    #[unsafe(no_mangle)]
    extern "C" fn coffee_test_touch_commit(event: &TouchEvent) {
        super::super::touch::commit(event)
    }

    pub(in crate::display) fn inspect() -> (View, bool) {
        locked(|input| (input.rotation.snapshot(), available()))
    }

    pub(in crate::display) fn begin(token: Token) -> Option<u8> {
        locked(|input| {
            input
                .rotation
                .begin(token, available())
                .then(|| input.rotation.snapshot().geometry.rotation)
        })
    }

    pub(in crate::display) fn finish(token: Token, succeeded: bool) -> Option<u32> {
        use crate::display::mailbox_adapter as layout;
        let commit = || unsafe { finish_locked(token, succeeded) };
        // Failure keeps the old layout. Without a mutex, no layout can
        // have been published. Check this under the same lock as warm
        // installation so a new publisher cannot enter before completion.
        let immediate = with_lock(|| (!succeeded || !layout::installed()).then(commit));
        let (result, generation) = match immediate {
            Some(result) => result,
            None => layout::commit_rotation(|| with_lock(commit))?,
        };
        signal(result);
        (result != Disposition::Rejected).then_some(generation)
    }
}
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) use panel::install_touch;
#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
pub(super) use panel::{begin, finish, inspect, poll, store};

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) unsafe fn reset_touch_locked() {
    unsafe { borrowed(|input| input.history.reset()) };
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) unsafe fn overwritten_locked() -> u32 {
    unsafe { borrowed(|input| input.history.overwritten) }
}

pub(super) unsafe fn status_locked(out: &mut crate::snapshots::DataPlaneStatus) {
    #[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
    {
        out.touch_input_available = panel::available().into();
    }
    unsafe { borrowed(|input| input.rotation.status(out)) }
}

#[cfg_attr(
    not(target_arch = "xtensa"),
    unsafe(export_name = "coffee_rotation_machine_locked")
)]
pub(crate) unsafe extern "C" fn rotation_machine_locked(
    out: &mut crate::snapshots::MachineSnapshot,
) {
    unsafe { borrowed(|input| input.rotation.machine(out)) }
}
