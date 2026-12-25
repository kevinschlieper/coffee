//! Only the payload of a reserved trace slot can be written outside the
//! lock. No raw destination or reservation escapes to the VM or host.
use super::{
    capture::{self, Receipt},
    client_adapter,
    trace::{CAPACITY, Packet, Record, Snapshot, Trace},
};
use core::{ffi::c_void, mem::MaybeUninit, ptr::NonNull};

unsafe extern "C" {
    fn coffee_trace_allocate(count: usize, size: usize) -> *mut Record;
    fn coffee_trace_release(records: *mut Record);
    fn coffee_scale_packet_copy(packet: *mut c_void, out: *mut u8, count: usize) -> bool;
    #[link_name = "coffee_trace_terminate"]
    pub(super) safe fn terminate(handle: u16, reason: u8) -> i32;
}

pub(super) fn with<T>(f: impl FnOnce(&mut Trace) -> T) -> T {
    client_adapter::trace(|_, trace| f(trace))
}

pub(super) fn allocate() -> bool {
    // SAFETY: the allocator returns zeroed, aligned storage for CAPACITY
    // records. Only the successful owner retains the loan, until reset.
    let storage = unsafe { coffee_trace_allocate(CAPACITY, size_of::<Record>()) };
    let installed = with(|trace| {
        let records = if storage.is_null() {
            &[]
        } else {
            unsafe { core::slice::from_raw_parts(storage, CAPACITY) }
        };
        trace.install(records)
    });
    if !installed && !storage.is_null() {
        unsafe { coffee_trace_release(storage) };
    }
    installed
}

pub(super) struct Mbuf(NonNull<c_void>);
pub(super) struct Transfer {
    cookie: u64,
    destination: *mut u8,
    count: u16,
}
impl Transfer {
    // The slot comes from permanent PSRAM. A nonzero count pins this
    // slot (COPYING) through the synchronous mbuf copy and commit.
    pub(super) fn reserve(trace: &mut Trace, packet: Packet, length: usize) -> Option<Self> {
        let (cookie, slot, count) = trace.reserve(packet, length, None)?;
        Some(Self {
            cookie,
            destination: slot.pdu.get().cast(),
            count,
        })
    }
    pub(super) fn cookie(&self) -> u64 {
        self.cookie
    }
    pub(super) fn copy(self, packet: Mbuf) -> Option<bool> {
        if self.count == 0 {
            return None;
        }
        Some(unsafe {
            coffee_scale_packet_copy(packet.0.as_ptr(), self.destination, self.count as usize)
        })
    }
}

#[unsafe(no_mangle)]
extern "C" fn coffee_trace_arm(seconds: u32, receipt: &mut MaybeUninit<Receipt>) {
    receipt.write(capture::arm(seconds));
}
#[unsafe(no_mangle)]
extern "C" fn coffee_trace_stop(receipt: &mut MaybeUninit<Receipt>) {
    receipt.write(capture::stop());
}
#[unsafe(no_mangle)]
extern "C" fn coffee_trace_status(out: &mut MaybeUninit<Snapshot>) -> bool {
    with(|trace| {
        out.write(trace.view);
        trace.failed
    })
}
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_trace_packet(
    direction: u8,
    handle: u16,
    cid: u16,
    packet: Option<NonNull<c_void>>,
    length: usize,
) -> u64 {
    let Some(packet) = packet else {
        return 0;
    };
    // SAFETY: the NimBLE caller keeps the mbuf live until return.
    capture::packet(direction, handle, cid, Mbuf(packet), length)
}
#[unsafe(no_mangle)]
extern "C" fn coffee_trace_fault(handle: u16, cid: u16, result: i32) -> u64 {
    capture::fault(handle, cid, result)
}
#[unsafe(no_mangle)]
extern "C" fn coffee_trace_finish(cookie: u64, result: i32) {
    if cookie != 0 {
        with(|trace| trace.finish(cookie, result));
    }
}
#[unsafe(no_mangle)]
extern "C" fn coffee_trace_timeout(
    handle: u16,
    cid: u16,
    opcode: u8,
    status: i32,
    reason: u8,
) -> i32 {
    capture::terminate(handle, cid, opcode, status, reason)
}
