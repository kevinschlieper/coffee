//! FreeRTOS resources are opaque. The gate grants a single caller access
//! to startup and rejects reentry without spinning or holding a shared lock.
use crate::boot::Startup;
use core::{
    cell::UnsafeCell,
    ffi::{CStr, c_void},
    mem,
    ptr::{self, NonNull},
    sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering},
};

struct Slot(UnsafeCell<Startup>);
// SAFETY: STARTING serializes all access. A failed attempt can be
// retried on a different attaching task only after the release store.
unsafe impl Sync for Slot {}
static STATE: Slot = Slot(UnsafeCell::new(Startup::EMPTY));
static STARTING: AtomicU32 = AtomicU32::new(0);
static STARTED: AtomicU32 = AtomicU32::new(0);
static STORAGE_WORKSPACE: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static BREW_WORKSPACE: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

#[inline(never)]
pub(crate) fn start() -> bool {
    if STARTING.swap(1, Ordering::Acquire) != 0 {
        return false;
    }
    // SAFETY: only the successful claimant can borrow the startup state.
    let result = unsafe { &mut *STATE.0.get() }.start();
    STARTING.store(0, Ordering::Release);
    result
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_data_plane_start() -> bool {
    start()
}

#[cfg_attr(
    not(target_arch = "xtensa"),
    unsafe(export_name = "coffee_data_plane_started")
)]
pub(crate) extern "C" fn ready() -> bool {
    STARTED.load(Ordering::Acquire) != 0
}

pub(super) fn started() {
    STARTED.store(1, Ordering::Release);
    crate::startup::started();
}

// A component witness can exercise the same publication step as the
// last successful boot operation without launching any platform tasks.
#[cfg(all(feature = "machine-host", not(target_arch = "xtensa")))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_publish_started() {
    started();
}

// The successful claimant consumes the boot-lifetime PSRAM allocation.
// Reattaching the VM cannot create a second workspace or borrow it.
pub(crate) fn take_brew() -> Option<&'static mut crate::pump::state::decision::Workspace> {
    let token = BREW_WORKSPACE.swap(ptr::null_mut(), Ordering::AcqRel);
    // SAFETY: the allocator supplies a fresh, aligned, zero-filled block
    // of exactly this size. Every field admits zero. Publication disarmed
    // the destructor, and the atomic swap grants the only mutable borrow.
    let workspace = unsafe {
        token
            .cast::<crate::pump::state::decision::Workspace>()
            .as_mut()?
    };
    workspace.initialize();
    Some(workspace)
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_boot_take_brew() -> *mut c_void {
    take_brew().map_or(ptr::null_mut(), |w| ptr::from_mut(w).cast())
}

#[repr(C)]
#[derive(Default)]
pub(super) struct Heap {
    pub free: u32,
    pub largest: u32,
}

type Handle = NonNull<c_void>;
pub(super) struct Pump(Option<Handle>);

unsafe extern "C" {
    fn coffee_start_heap(out: &mut Heap);
    fn coffee_slot_lock(enter: bool);
    fn coffee_start_capture_lock() -> Option<Handle>;
    fn coffee_start_ui_lock() -> Option<Handle>;
    fn coffee_start_reserve(resource: u8, input: Option<Handle>, bytes: usize) -> Option<Handle>;
    fn coffee_start_release(resource: u8, token: Handle);
    safe fn coffee_slot_clock() -> u64;
    safe fn coffee_start_storage() -> bool;
    fn coffee_start_reader(telemetry: Handle) -> bool;
    fn coffee_start_touch() -> *mut c_void;
    #[link_name = "coffee_start_display"]
    pub(super) safe fn display() -> bool;
    fn coffee_start_pump() -> Option<Handle>;
    fn coffee_pump_notify(task: Handle);
}

pub(super) fn capture_lock() -> bool {
    // SAFETY: initialization retries only on failure. A successful
    // mutex is retained across workspace restarts and subsequent boot failures.
    let Some(mutex) = (unsafe { coffee_start_capture_lock() }) else {
        return false;
    };
    unsafe { crate::display::install_capture(mutex) };
    true
}

pub(super) fn ui_lock() -> bool {
    let Some(mutex) = (unsafe { coffee_start_ui_lock() }) else {
        return false;
    };
    // SAFETY: the boot claim serializes creation across reattachments.
    unsafe { crate::display::install_ui(mutex) };
    true
}

pub(super) fn wake_init() -> bool {
    // SAFETY: the boot claim excludes any concurrent attempt.
    unsafe { crate::wake_adapter::start() }
}

pub(super) fn touch() -> bool {
    // The RTOS owns this task until reboot. No handle is installed on failure.
    let task = unsafe { coffee_start_touch() };
    crate::display::install_touch(task);
    !task.is_null()
}

pub(super) use crate::recorder::mail_adapter::{gate, wait};
pub(super) use crate::startup::{begin, flush};

pub(super) fn checkpoint(
    stage: &'static CStr,
    status: &'static CStr,
    error: Option<&'static CStr>,
) {
    crate::startup::checkpoint(stage, c"main", status, error);
}

pub(super) fn sample() -> Heap {
    let mut before = Heap::default();
    unsafe { coffee_start_heap(&mut before) };
    before
}

struct Diagnostic(UnsafeCell<[u8; 144]>);
// SAFETY: STARTING serializes writers. A writer first withdraws the
// publication under the reader lock, draining any copy in progress.
// Readers cannot take a reference while the writer formats the next error.
unsafe impl Sync for Diagnostic {}
static DETAIL: Diagnostic = Diagnostic(UnsafeCell::new([0; 144]));
static PUBLISHED: AtomicBool = AtomicBool::new(false);

pub(super) fn clear_failure() {
    unsafe {
        coffee_slot_lock(true);
        PUBLISHED.store(false, Ordering::Release);
        coffee_slot_lock(false);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_data_plane_start_error(buffer: *mut u8, capacity: usize) {
    if buffer.is_null() || capacity == 0 {
        return;
    }
    // SAFETY: caller provides writable storage for capacity bytes.
    // Always terminate, even when the caller supplied a one-byte buffer.
    let len = capacity.min(144);
    unsafe {
        coffee_slot_lock(true);
        if PUBLISHED.load(Ordering::Acquire) {
            ptr::copy_nonoverlapping(DETAIL.0.get().cast::<u8>(), buffer, len);
        } else {
            buffer.write(0);
        }
        coffee_slot_lock(false);
        buffer.add(len - 1).write(0);
    }
}

#[inline(never)]
fn report_failure(stage: &'static CStr, before: Heap, task: bool) {
    let after = sample();
    clear_failure();
    // SAFETY: the single attaching caller owns this unpublished slot.
    // Once published, even the writer borrows the result immutably.
    unsafe { crate::boot::detail(stage, &before, &after, &mut *DETAIL.0.get()) };
    let line = unsafe { &*DETAIL.0.get() };
    PUBLISHED.store(true, Ordering::Release);
    // SAFETY: both sinks copy the terminated text before returning.
    let text =
        CStr::from_bytes_until_nul(line).unwrap_or(c"native data-plane worker allocation failed");
    crate::startup::fail(c"data_plane_start_allocation_failed", c"main", Some(text));
    if task {
        crate::storage::health::error(text);
    }
}

pub(super) fn failure(stage: &'static CStr, before: Heap) {
    report_failure(stage, before, false);
}

pub(super) fn task_failure(stage: &'static CStr, before: Heap) {
    report_failure(stage, before, true);
}

pub(super) fn pump() -> Pump {
    Pump(unsafe { coffee_start_pump() })
}

// This permanent worker has no consumer until task creation succeeds.
// A notification may race the return from xTaskCreate. The owner checks
// the pending drive and telemetry edge under the same lock as publication.
static PUMP_TASK: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

pub(super) fn initialize() {
    // SAFETY: this is the machine publication lock. No storage escapes.
    unsafe {
        coffee_slot_lock(true);
        crate::pump::state::initialize_locked();
        coffee_slot_lock(false);
    }
}

pub(super) fn publish_pump(task: Pump) -> bool {
    // SAFETY: only the startup owner can publish this boot-lifetime task.
    // The slot and the drive become visible before releasing the lock.
    unsafe {
        coffee_slot_lock(true);
        let wake = crate::pump::state::worker_created_locked(task.0.is_some());
        PUMP_TASK.store(
            task.0.map_or(ptr::null_mut(), NonNull::as_ptr),
            Ordering::Release,
        );
        coffee_slot_lock(false);
        wake
    }
}

pub(crate) fn notify_pump() {
    if let Some(task) = NonNull::new(PUMP_TASK.load(Ordering::Acquire)) {
        // SAFETY: FreeRTOS owns this handle until reboot.
        unsafe { coffee_pump_notify(task) }
    }
}

// Pump-only traces enter after startup and use the same spawn and
// publication path as the complete machine replay.
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_launch_pump() {
    crate::boot::launch_pump();
}

include!(concat!(env!("OUT_DIR"), "/boot_resources.rs"));

// Unpublished handles are linear. Only successful worker creation disarms
// cleanup. For a static queue the control block must be deleted before
// FreeRTOS loses access to the item array.
struct Reservation<const KIND: u8>(Handle);

impl<const KIND: u8> Reservation<KIND> {
    fn new(name: &'static CStr, input: Option<Handle>) -> Option<Self> {
        let before = sample();
        // SAFETY: callers pair the static control block with its own item
        // array. Other constructors take no input and return a fresh token.
        let bytes = match KIND {
            SHOTS => crate::storage::BLOCK_BYTES,
            JSON => crate::snapshots::SHOT_JOB_RESULT_MAX,
            OTA => size_of::<crate::snapshots::UpdateRequest>(),
            BREW => size_of::<crate::pump::state::decision::Workspace>(),
            TELEMETRY => crate::recorder::mail_adapter::coffee_telemetry_bytes(),
            CAPTURE_ITEMS | CAPTURES => {
                crate::recorder::mail_adapter::coffee_telemetry_item_bytes()
            }
            EVENT_ITEMS | EVENTS => size_of::<crate::snapshots::ShotEvent>(),
            JOB_ITEMS | JOBS => crate::storage::JOB_BYTES,
            LOGS => size_of::<crate::snapshots::LogRequest>(),
            _ => 0,
        };
        match unsafe { coffee_start_reserve(KIND, input, bytes) } {
            Some(handle) => Some(Self(handle)),
            None => {
                failure(name, before);
                None
            }
        }
    }
}

impl<const KIND: u8> Drop for Reservation<KIND> {
    fn drop(&mut self) {
        // SAFETY: only an untransferred token reaches this destructor.
        unsafe { coffee_start_release(KIND, self.0) }
    }
}

struct Queue<const BUFFER: u8, const QUEUE: u8> {
    control: Reservation<QUEUE>,
    _items: Reservation<BUFFER>,
}

impl<const BUFFER: u8, const QUEUE: u8> Queue<BUFFER, QUEUE> {
    fn new(buffer: &'static CStr, queue: &'static CStr) -> Option<Self> {
        let items = Reservation::new(buffer, None)?;
        let control = Reservation::new(queue, Some(items.0))?;
        Some(Self {
            control,
            _items: items,
        })
    }
}

pub(super) struct Queues {
    ota: Reservation<OTA>,
    logs: Reservation<LOGS>,
    jobs: Queue<JOB_ITEMS, JOBS>,
    events: Queue<EVENT_ITEMS, EVENTS>,
    captures: Queue<CAPTURE_ITEMS, CAPTURES>,
}

impl Queues {
    pub(super) fn allocate() -> Option<Self> {
        let captures = Queue::new(c"telemetry PSRAM buffer", c"telemetry static queue")?;
        let events = Queue::new(c"shot event PSRAM buffer", c"shot event static queue")?;
        let jobs = Queue::new(c"shot job queue", c"shot job queue")?;
        let logs = Reservation::new(c"storage log queue", None)?;
        let ota = Reservation::new(c"OTA queue", None)?;
        Some(Self {
            ota,
            logs,
            jobs,
            events,
            captures,
        })
    }

    pub(super) fn bind(self) -> Bound {
        // SAFETY: storage is not running. Failed creation unbinds before
        // these queue handles can drop. Successful creation retains them.
        unsafe {
            let events = self.events.control.0;
            let capacity = crate::storage::ports_adapter::coffee_event_space(events);
            crate::storage::ports_adapter::bind(
                events,
                self.jobs.control.0,
                self.logs.0,
                self.ota.0,
            );
            let now = coffee_slot_clock();
            coffee_slot_lock(true);
            bind_locked(capacity, now);
            coffee_slot_lock(false);
        }
        Bound(self)
    }
}

pub(super) struct Bound(Queues);
impl Drop for Bound {
    fn drop(&mut self) {
        // Remove all published pointers before dropping the queues.
        unsafe { crate::storage::ports_adapter::withdraw() };
    }
}

impl Bound {
    pub(super) fn publish(self) {
        crate::storage::ports_adapter::publish();
        // SAFETY: this exact queue uses Item-sized slots. Both the queue
        // control block and its backing array are retained until reboot.
        unsafe { crate::recorder::mail_adapter::publish(self.0.captures.control.0) };
        mem::forget(self);
    }
}

pub(super) struct Storage {
    block: Reservation<SHOTS>,
    _json: Reservation<JSON>,
}
impl Storage {
    pub(super) fn allocate() -> Option<Self> {
        let name = c"shot query PSRAM buffers";
        let block = Reservation::new(name, None)?;
        let json = Reservation::new(name, None)?;
        // SAFETY: both reservations remain owned by this transaction.
        // On failed creation both drop. On success the worker keeps both.
        unsafe { crate::storage::bind_json(block.0, json.0) };
        Some(Self { block, _json: json })
    }

    pub(super) fn launch(self) -> Result<(), Self> {
        // The worker can preempt creation. It consumes this pointer
        // exactly once, and only a failed launch can return the lease.
        STORAGE_WORKSPACE.store(self.block.0.as_ptr(), Ordering::Release);
        if coffee_start_storage() {
            mem::forget(self);
            Ok(())
        } else {
            STORAGE_WORKSPACE.store(ptr::null_mut(), Ordering::Release);
            Err(self)
        }
    }
}

pub(crate) fn take_storage() -> *mut c_void {
    STORAGE_WORKSPACE.swap(ptr::null_mut(), Ordering::AcqRel)
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_storage_pending() -> *mut c_void {
    STORAGE_WORKSPACE.load(Ordering::Acquire)
}

pub(super) struct Telemetry(Reservation<TELEMETRY>);
impl Telemetry {
    pub(super) fn allocate() -> Option<Self> {
        Reservation::new(c"telemetry state PSRAM", None).map(Self)
    }

    pub(super) fn launch(self) -> Result<(), Self> {
        if unsafe { coffee_start_reader(self.0.0) } {
            mem::forget(self);
            Ok(())
        } else {
            Err(self)
        }
    }
}

pub(super) struct Brew(Reservation<BREW>);
impl Brew {
    pub(super) fn allocate() -> Option<Self> {
        Reservation::new(c"brew pump decision scratch PSRAM", None).map(Self)
    }

    pub(super) fn publish(self) {
        BREW_WORKSPACE.store(self.0.0.as_ptr(), Ordering::Release);
        mem::forget(self);
    }
}

use crate::{
    brew::{observations::Observations, recipes::Recipes},
    pump::state::Owner,
    snapshots::{DataPlaneStatus, MachineSnapshot},
};

pub(super) struct Binding<'a> {
    pub machine: &'a mut MachineSnapshot,
    pub status: &'a mut DataPlaneStatus,
    pub readings: &'a mut Observations,
    pub pump: &'a mut Owner,
    pub recipes: &'a mut Recipes,
    _locked: (),
}

// SAFETY: only the startup adapter constructs a Binding, and the
// caller holds the data-plane lock throughout. The shared owners below
// are disjoint from the five exclusive loans and retain no references.
impl Binding<'_> {
    pub fn targets(&self) -> (f32, f32, bool) {
        unsafe { crate::job_adapter::targets_locked() }
    }

    pub fn bind_storage(&mut self) {
        unsafe { crate::storage::bind_locked() }
    }

    pub fn take_wake(&mut self) -> Option<u64> {
        unsafe { crate::identity_adapter::take_locked() }
    }

    pub fn bind_telemetry(&mut self, now: u64) {
        unsafe { crate::inbox_adapter::bind_locked(now) }
    }
}

#[inline(never)]
unsafe fn bind_locked(capacity: u32, now: u64) {
    // All five records are withdrawn during binding. Boot holds s_lock
    // and has not published the queue to any producer.
    unsafe { crate::display::reset_touch_locked() };
    unsafe {
        crate::machine_adapter::locked(|state| {
            Binding {
                machine: &mut state.snapshot,
                status: &mut state.status,
                readings: &mut state.readings,
                pump: &mut state.pump,
                recipes: &mut state.recipes,
                _locked: (),
            }
            .bind(capacity, now)
        })
    };
}
