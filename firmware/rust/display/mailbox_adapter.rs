//! The PSRAM block lives until reset. The parser reservation covers both
//! command decoding and submission with the VM lock released. The display
//! task can copy the published part independently while a frame is parsed.
use super::{admit::op::MAX_COMMANDS, mailbox::Frame, rotation_adapter::geometry};
use crate::snapshots::{DisplayLayout as Layout, Graph, UiCommand};
use core::{
    ffi::c_void,
    mem::MaybeUninit,
    ptr::{self, NonNull},
    sync::atomic::{AtomicPtr, AtomicU32, Ordering},
};

struct Mailbox {
    commands: [UiCommand; MAX_COMMANDS],
    graph: Graph,
    published: Layout,
}
const _: () = assert!(size_of::<Mailbox>() <= 32 * 1024);

type Mutex = NonNull<c_void>;
static MUTEX: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static MAILBOX: AtomicPtr<Mailbox> = AtomicPtr::new(ptr::null_mut());
static ATTEMPTED: AtomicU32 = AtomicU32::new(0);
const FREE: u32 = 0;
const DECODING: u32 = 1;
const SUBMITTED: u32 = 2;
static PARSER: AtomicU32 = AtomicU32::new(FREE);

unsafe extern "C" {
    fn coffee_layout_allocate(size: usize) -> *mut core::ffi::c_void;
    fn coffee_layout_lock(mutex: Mutex, wait: bool) -> bool;
    fn coffee_layout_unlock(mutex: Mutex);
}

// SAFETY: the boot owner only retries a failed allocation. After a
// successful installation the handle stays live until reboot.
#[cfg_attr(
    not(target_arch = "xtensa"),
    unsafe(export_name = "coffee_test_install_ui")
)]
pub(crate) unsafe extern "C" fn install(mutex: Mutex) {
    // Serialize the transition from unavailable with rotation completion.
    super::presentation_adapter::with_lock(|| MUTEX.store(mutex.as_ptr(), Ordering::Release));
}

pub(super) fn installed() -> bool {
    !MUTEX.load(Ordering::Acquire).is_null()
}

fn with_mutex<T>(wait: bool, action: impl FnOnce() -> T) -> Option<T> {
    let mutex = Mutex::new(MUTEX.load(Ordering::Acquire))?;
    if !unsafe { coffee_layout_lock(mutex, wait) } {
        return None;
    }
    let result = action();
    // SAFETY: release only the handle we actually acquired.
    unsafe { coffee_layout_unlock(mutex) };
    Some(result)
}

pub(super) fn ready_for_rotation() -> bool {
    // A busy publisher defers the attempt. The panel may still rotate
    // when editing is unavailable. Never hold the mutex over panel I/O.
    !installed() || with_mutex(false, || ()).is_some()
}

#[inline(never)]
pub(crate) fn open() -> bool {
    // Startup is serialized. A reattach keeps the existing block and
    // never retries a failed allocation against the internal heap.
    if ATTEMPTED.swap(1, Ordering::Relaxed) != 0 {
        return !MAILBOX.load(Ordering::Acquire).is_null();
    }
    // SAFETY: the allocator supplies a fresh, aligned zeroed block. All
    // mailbox records contain integers only. Zero denotes an empty layout.
    let slot = unsafe { coffee_layout_allocate(size_of::<Mailbox>()) }.cast::<Mailbox>();
    let available = !slot.is_null();
    MAILBOX.store(slot, Ordering::Release);
    super::presentation_adapter::storage(available);
    available
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_layout_parse_begin(
    commands: &mut MaybeUninit<*mut UiCommand>,
    graph: &mut MaybeUninit<*mut Graph>,
) -> bool {
    let slot = MAILBOX.load(Ordering::Acquire);
    if slot.is_null()
        || PARSER
            .compare_exchange(FREE, DECODING, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
    {
        return false;
    }
    // SAFETY: only this parser can touch these fields until cancellation
    // or transfer to a validation or publication call.
    // Never form a reference to the whole block during either loan.
    unsafe {
        commands.write((&raw mut (*slot).commands).cast());
        graph.write(&raw mut (*slot).graph);
    }
    true
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_layout_parse_end() {
    // Cancel a syntax error. A publishing frame owns its own release.
    let _ = PARSER.compare_exchange(DECODING, FREE, Ordering::Release, Ordering::Relaxed);
}

// The binding gives back its exclusive loan before either entry below.
// A frame cannot outlive this guard. No caller-supplied pointer is accepted.
struct Parsed(NonNull<Mailbox>);

impl Parsed {
    unsafe fn take() -> Option<Self> {
        let slot = NonNull::new(MAILBOX.load(Ordering::Acquire))?;
        PARSER
            .compare_exchange(DECODING, SUBMITTED, Ordering::Acquire, Ordering::Relaxed)
            .ok()?;
        Some(Self(slot))
    }

    fn admit(&self, count: usize, has_graph: bool, expected: u32) -> Option<Frame<'_>> {
        if !(1..=MAX_COMMANDS).contains(&count) {
            return None;
        }
        let slot = self.0.as_ptr();
        // SAFETY: the initialized command and graph fields cannot be
        // edited until this reservation drops. The renderer and rotation
        // owner use only the disjoint published layout.
        let commands = unsafe { &(*slot).commands };
        let graph = has_graph.then(|| unsafe { &(*slot).graph });
        Frame::admit(&commands[..count], graph, expected, geometry())
    }
}

impl Drop for Parsed {
    fn drop(&mut self) {
        PARSER.store(FREE, Ordering::Release);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_layout_validate(count: usize, has_graph: bool, expected: u32) -> bool {
    unsafe { Parsed::take() }.is_some_and(|p| p.admit(count, has_graph, expected).is_some())
}

fn locked(wait: bool, action: impl FnOnce(&mut Layout) -> bool) -> bool {
    let slot = MAILBOX.load(Ordering::Acquire);
    if slot.is_null() {
        return false;
    }
    // SAFETY: the UI mutex excludes the publisher, display snapshot and
    // rotation invalidation. The parser fields are never borrowed here.
    with_mutex(wait, || action(unsafe { &mut (*slot).published })).unwrap_or(false)
}

#[repr(u8)]
enum Publication {
    Busy,
    Published,
    Invalid,
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_layout_submit(
    count: usize,
    has_graph: bool,
    expected: u32,
) -> Publication {
    let Some(parsed) = (unsafe { Parsed::take() }) else {
        return Publication::Busy;
    };
    let Some(input) = parsed.admit(count, has_graph, expected) else {
        return Publication::Invalid;
    };
    let submitted = locked(true, |layout| {
        if !layout.publish(input, geometry()) {
            return false;
        }
        // Identical frames refresh the timestamp without another generation.
        super::presentation_adapter::published(layout.generation, layout.count);
        true
    });
    if submitted {
        Publication::Published
    } else {
        Publication::Busy
    }
}

#[inline(never)]
pub(super) fn snapshot(out: &mut Layout) -> bool {
    // The panel task exclusively owns its detached, zero-initialized buffer.
    locked(false, |layout| layout.snapshot(out, geometry().generation))
}

#[inline(never)]
fn invalidate() {
    let slot = MAILBOX.load(Ordering::Acquire);
    if !slot.is_null() {
        // SAFETY: the only caller owns the UI mutex.
        unsafe { (*slot).published.invalidate() };
    }
}

pub(super) fn commit_rotation<T>(commit: impl FnOnce() -> T) -> Option<T> {
    // Publication may have completed during sprite allocation. Invalidate
    // its old geometry and commit the replacement as one short operation.
    with_mutex(true, || {
        invalidate();
        commit()
    })
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_layout_open() -> bool {
    open()
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_layout_snapshot(out: &mut Layout) -> bool {
    snapshot(out)
}
