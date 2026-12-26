//! The startup allocation and the two queues are handed to a single
//! consumer. Raw slots stay here. No references survive an I/O operation.
use super::{
    database::Handle, delivery_adapter, fit_adapter, request_adapter::worker,
    sqlite_adapter::Store, task::Storage,
};
use crate::{
    Context,
    snapshots::{ShotEvent, ShotLoss},
};
use core::{ffi::CStr, mem::MaybeUninit, ptr::NonNull};

unsafe extern "C" {
    #[cfg(not(target_arch = "xtensa"))]
    fn coffee_sd_test_database() -> *const core::ffi::c_char;
    #[link_name = "coffee_storage_wait"]
    pub(super) safe fn wait();
}
pub(super) fn depth() -> Option<u32> {
    super::ports_adapter::Events::get().map(|queue| queue.depth())
}

// One PSRAM block holds the long-lived consumers, a transient I/O area
// and a separate query/fit arena. Only the host fixtures inspect this layout.
// Keep JSON separate so startup does not need a single contiguous 70 KiB.
#[repr(C, align(8))]
struct Slot<const N: usize>([MaybeUninit<u8>; N]);

#[repr(C)]
struct Block {
    update: Slot<{ crate::ota::WORKSPACE_BYTES }>,
    writer: Slot<96>,
    buffer: Slot<2048>,
    db: super::database::Status,
    retry: u64,
    json: Context,
    query: Slot<{ super::fit::QUERY_BYTES }>,
}

pub(crate) const BLOCK_BYTES: usize = size_of::<Block>();

// SAFETY: both reservations are disjoint, unpublished and exclusively
// owned by startup. Neither one can be released after a successful launch.
pub(crate) unsafe fn bind_json(
    context: NonNull<core::ffi::c_void>,
    json: NonNull<core::ffi::c_void>,
) {
    unsafe { (*context.cast::<Block>().as_ptr()).json = json.as_ptr() }
}

pub(super) struct Workspace {
    update: *mut crate::ota::Consumer,
    db: Handle,
    retry: *mut u64,
    query: *mut MaybeUninit<worker::Slot>,
    json: *mut worker::Json,
    buffer: Context,
    writer: *mut super::logs::Writer,
}

const LOSS_OFFSET: usize = size_of::<ShotEvent>().next_multiple_of(align_of::<ShotLoss>());
const _: () = {
    assert!(align_of::<Block>() <= 8);
    assert!(align_of::<ShotEvent>() <= 8 && align_of::<ShotLoss>() <= 8);
    assert!(align_of::<super::request_adapter::Request>() <= 8);
    assert!(LOSS_OFFSET + size_of::<ShotLoss>() <= 2048);
    assert!(size_of::<super::request_adapter::Request>() <= 2048);
};

impl Workspace {
    // SAFETY: the boot transaction granted a single worker this block.
    // Split it without borrowing the I/O bytes as an initialized record
    // or aliasing a live database status, capture, or partially fitted query.
    #[inline(never)]
    unsafe fn take(context: Context) -> Self {
        let block = context.cast::<Block>();
        unsafe {
            Self {
                update: (&raw mut (*block).update).cast(),
                db: NonNull::new((&raw mut (*block).db).cast()),
                retry: &raw mut (*block).retry,
                query: (&raw mut (*block).query).cast(),
                json: (*block).json.cast(),
                buffer: (&raw mut (*block).buffer).cast(),
                writer: (&raw mut (*block).writer).cast(),
            }
        }
    }

    #[cfg(not(target_arch = "xtensa"))]
    pub(super) fn finish(self) {
        // The replay models shutdown only after the final storage turn.
        unsafe {
            self.update.drop_in_place();
            self.writer.drop_in_place();
        }
    }
    pub(super) fn ready(&self) -> bool {
        Store::attach(self.db).available()
    }
    pub(super) fn database_retry(&self) -> u64 {
        unsafe { *self.retry }
    }
    #[inline(always)]
    pub(super) fn open(&mut self, _card: &super::media::Volume, initial: bool) {
        #[cfg(target_arch = "xtensa")]
        let path = c"/sd/coffee-data/coffee.sqlite3";
        #[cfg(not(target_arch = "xtensa"))]
        let path = unsafe {
            let path = coffee_sd_test_database();
            if path.is_null() {
                return;
            }
            CStr::from_ptr(path)
        };
        // SAFETY: this task owns the mounted volume and both disjoint
        // slots. A redundant startup leaves a pending fit untouched.
        unsafe {
            worker::restore::start(self.db, &mut *self.query, &mut *self.retry, path, initial);
        }
    }

    #[inline(always)]
    pub(super) fn restore_update(&mut self) -> Result<(), &'static CStr> {
        // SAFETY: this turn exclusively borrows the aligned scratch slot.
        // The OTA owner initializes each view before it reads that view.
        crate::ota::mount(unsafe { &mut *self.buffer.cast() })
    }
    #[inline(always)]
    pub(super) fn capture(&mut self, mounted: bool) -> bool {
        // The JSON buffer, writer slot and transient input cannot alias.
        let line = unsafe { &mut *self.json.cast::<super::log_adapter::Line>() };
        let (writer, arena) = self.logs();
        writer.capture(arena, line, mounted)
    }
    #[inline(always)]
    pub(super) fn logs(&mut self) -> (&mut super::logs::Writer, &mut super::log_adapter::Arena) {
        // The task initializes the persistent slot before mounting. Neither
        // view escapes this turn or overlaps a borrowed query or activation.
        unsafe { (&mut *self.writer, &mut *self.buffer.cast()) }
    }
    #[inline(always)]
    pub(super) fn ota(&mut self, mounted: bool) -> bool {
        // The task initialized both persistent owners before mounting.
        // Scratch occupies a third aligned slot and is borrowed for one turn.
        unsafe {
            crate::ota::execute(
                &mut *self.update,
                mounted,
                &mut *self.buffer.cast(),
                &mut *self.writer,
            )
        }
    }
    #[inline(always)]
    pub(super) fn debug(&mut self) -> bool {
        super::sqlite_adapter::persist_debug(self.db)
    }
    pub(super) fn fitting(&self) -> bool {
        Store::client(self.db)
            .and_then(|db| db.fit_slot())
            .is_some()
    }
    #[inline(always)]
    pub(super) fn fit(&mut self) {
        // SAFETY: the reservation pins the task's query arena across pages.
        // next still checks the current session and exact slot before using it.
        unsafe {
            fit_adapter::next(self.db, &mut *self.query.cast());
        }
    }

    #[inline(always)]
    pub(super) fn receive(&mut self, waiting: &mut bool) -> Option<Event<'_>> {
        // A successful receive initializes the whole event. The exclusive
        // token prevents another read or query before its consumption.
        unsafe {
            let item = &mut *self.buffer.cast::<MaybeUninit<ShotEvent>>();
            delivery_adapter::take(self.db, item, waiting).then_some(Event(self))
        }
    }

    #[inline(always)]
    fn deliver(&mut self, item: Option<core::ptr::NonNull<ShotEvent>>) -> bool {
        // The aligned loss view follows the event in a disjoint suffix.
        unsafe {
            delivery_adapter::deliver(
                self.db,
                &mut *self.query.cast(),
                &mut *self.retry,
                item.map(|p| p.as_ref()),
                &mut *self.buffer.byte_add(LOSS_OFFSET).cast(),
            )
        }
    }
    #[inline(always)]
    pub(super) fn recover_loss(&mut self) -> bool {
        self.deliver(None)
    }

    #[inline(always)]
    pub(super) fn request(&mut self) -> Option<Job<'_>> {
        // The request and event views overlap. A request borrow excludes
        // a second receive until the first request has been consumed.
        unsafe {
            let slot = &mut *self
                .buffer
                .cast::<MaybeUninit<super::request_adapter::Request>>();
            super::ports_adapter::Jobs::get()?
                .receive(slot)
                .then_some(Job(self))
        }
    }
}

pub(super) struct Event<'a>(&'a mut Workspace);
impl Event<'_> {
    #[inline(always)]
    pub(super) fn deliver(self) {
        self.0
            .deliver(core::ptr::NonNull::new(self.0.buffer.cast()));
    }
}
pub(super) struct Job<'a>(&'a mut Workspace);
impl Job<'_> {
    #[inline(always)]
    pub(super) fn run(self) {
        let io = self.0;
        // SAFETY: this token owns a successfully received request.
        unsafe {
            let buffers = io.json.as_mut().map(|out| (&mut *io.query, out));
            worker::query(io.db, &mut *io.buffer.cast(), buffers, &mut *io.retry);
        }
    }
}

// All capacities come from the Rust allocation. The RTOS entry receives
// no pointer to a second layout or to the task's private database.
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_storage_task(_unused: Context) {
    let context = crate::boot_adapter::take_storage();
    if context.is_null() {
        return;
    }
    super::ports_adapter::publish();
    let io = unsafe { Workspace::take(context) };
    unsafe {
        crate::ota::Consumer::init(io.update);
        io.writer.write(super::logs::Writer::EMPTY)
    };
    let mut storage = Storage::start(io);
    loop {
        storage.cycle();
        #[cfg(not(target_arch = "xtensa"))]
        {
            unsafe extern "C" {
                safe fn coffee_storage_test_finished() -> bool;
            }
            if coffee_storage_test_finished() {
                storage.finish();
                return;
            }
        }
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_storage_test_drain(context: Context, mounted: bool) -> bool {
    super::task::test_drain(&mut unsafe { Workspace::take(context) }, mounted)
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_storage_test_query(context: Context) -> bool {
    unsafe { Workspace::take(context) }.query()
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_storage_test_loss(context: Context) -> bool {
    unsafe { Workspace::take(context) }.loss()
}
