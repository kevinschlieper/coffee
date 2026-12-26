//! Initialize the owner's large buffers in place and bound the incoming
//! byte views used by the control and service bindings.
use super::*;

// These types contain only integers, booleans, arrays and the zero-tag
// Idle variant. Clear in place, never materialize a Core on a task stack.
pub(super) trait Reset: Sized {
    fn empty(out: &mut MaybeUninit<Self>) -> &mut Self;
    fn clear(&mut self);
}
macro_rules! reset {
    ($($ty:ty),+) => {$(
        impl Reset for $ty {
            fn empty(out: &mut MaybeUninit<Self>) -> &mut Self {
                // SAFETY: every listed type admits the all-zero representation.
                // Write the whole destination, including unused slots and padding.
                unsafe {
                    out.as_mut_ptr().write_bytes(0, 1);
                    out.assume_init_mut()
                }
            }
            fn clear(&mut self) {
                unsafe { core::ptr::write_bytes(self, 0, 1) }
            }
        }
    )+};
}
reset!(
    Plan,
    Poll,
    ServiceRequest,
    RequestLedger,
    RequestReceipt,
    Core,
    Session,
    Injection,
    SteamWater,
    Preinfusion,
    StartupPrime,
    Owner,
    Program,
    Event,
    Candidate,
    Rescan,
    PendingService,
    Contribution,
    Observation,
    [Owner; 8],
    [Descriptor; 2],
    [PlanBank; 2],
    [ConsumedId; 64],
    [Injection; 2],
    [Observation; 32]
);

// Bounded C string view. The C caller supplies readable storage up to a
// terminator or capacity. Never borrow or retain one beyond the entry point.
pub(super) unsafe fn name(input: &*const u8, cap: usize) -> Option<&[u8]> {
    let p = *input;
    if p.is_null() {
        return None;
    }
    for n in 0..cap {
        if unsafe { *p.add(n) } == 0 {
            return Some(unsafe { core::slice::from_raw_parts(p, n) });
        }
    }
    None
}

// Return exactly the span that produced the detached command so its
// fingerprint cannot be taken from a second view of a VM object.
// SAFETY: the caller holds the complete, immutable input under the GIL
// for this synchronous call. The native output is a separate allocation.
#[inline(never)]
pub(super) unsafe fn decode_plan<'a>(
    input: &'a *const u8,
    len: usize,
    out: &mut MaybeUninit<Plan>,
) -> Option<&'a [u8]> {
    if input.is_null() || !(4..=4608).contains(&len) {
        return None;
    }
    let data = unsafe { core::slice::from_raw_parts(*input, len) };
    wire::plan(data, out).then_some(data)
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_decode_plan(
    bytes: *const u8,
    len: usize,
    out: Option<&mut MaybeUninit<Plan>>,
) -> bool {
    out.is_some_and(|out| unsafe { decode_plan(&bytes, len, out) }.is_some())
}

#[inline(never)]
pub(super) unsafe fn decode_service<'a>(
    input: &'a *const u8,
    len: usize,
    out: &mut MaybeUninit<ServiceRequest>,
) -> Option<&'a [u8]> {
    if input.is_null() || !(9..=1024).contains(&len) {
        return None;
    }
    let data = unsafe { core::slice::from_raw_parts(*input, len) };
    wire::service(data, out).then_some(data)
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_decode_service_request(
    bytes: *const u8,
    len: usize,
    out: Option<&mut MaybeUninit<ServiceRequest>>,
) -> bool {
    out.is_some_and(|out| unsafe { decode_service(&bytes, len, out) }.is_some())
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub extern "C" fn coffee_control_validate_descriptor(desc: Option<&Descriptor>) -> bool {
    desc.is_some_and(Descriptor::valid)
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_control_validate_frame(
    desc: Option<&Descriptor>,
    bytes: *const u8,
    len: usize,
) -> bool {
    let Some(desc) = desc else {
        return false;
    };
    !bytes.is_null()
        && desc.valid()
        && len == desc.length as usize
        && desc.accepts(unsafe { core::slice::from_raw_parts(bytes, len) })
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub extern "C" fn coffee_control_core_init(core: Output<Core>) {
    if let Some(c) = core {
        Core::empty(c);
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub extern "C" fn coffee_control_direction_enabled(c: Option<&Core>, d: u32) -> bool {
    c.is_some_and(|c| c.direction_enabled(d as usize))
}

#[cfg(not(target_arch = "xtensa"))]
impl Core {
    pub(super) unsafe fn matches(&self, id: *const u8) -> bool {
        unsafe { name(&id, 64) }.is_some_and(|id| matches_id(&self.session.session_id, id))
    }
}
