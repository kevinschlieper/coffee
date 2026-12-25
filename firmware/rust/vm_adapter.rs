//! Native reply storage spans a command and Python result construction.
//! No Python object, buffer view or interpreter stack address is retained.
use crate::{snapshots::BrewReply, vm};
use core::{cell::UnsafeCell, mem::MaybeUninit, ptr::NonNull};

unsafe extern "C" {
    #[link_name = "coffee_brew_tick"]
    pub(super) safe fn clock() -> u64;
    #[link_name = "coffee_control_wait_tick"]
    pub(super) safe fn wait_tick();
    fn coffee_slot_free(block: NonNull<u8>);
    // Only the isolated GIL test replaces the machine. The combined
    // replay runs the real workspace revocation and cleanup.
    #[cfg(not(any(target_arch = "xtensa", feature = "workspace-host")))]
    #[link_name = "coffee_test_client_detach"]
    safe fn detach() -> bool;
}
#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
use crate::client::workspace::detach;

#[unsafe(no_mangle)]
extern "C" fn coffee_vm_call_begin() {
    vm::begin();
}
#[unsafe(no_mangle)]
extern "C" fn coffee_vm_call_complete() {
    vm::complete();
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_vm_pending() -> u32 {
    vm::pending()
}

// The detached reply starts at offset zero. Another native call may still be
// writing it while a thread with the GIL links or unlinks an unrelated
// reply. Never form a reference to the entire node or its payload.
#[repr(C)]
struct Reply {
    payload: MaybeUninit<BrewReply>,
    next: Option<NonNull<Reply>>,
}

struct Registry(UnsafeCell<Option<NonNull<Reply>>>);
// SAFETY: the GIL serializes the head and all next pointers. Native calls
// own only the payload field. Bulk retirement additionally requires zero
// pending native calls and a VM that cannot resume its old threads.
unsafe impl Sync for Registry {}
static REPLIES: Registry = Registry(UnsafeCell::new(None));

#[unsafe(no_mangle)]
extern "C" fn coffee_vm_reply_bytes() -> usize {
    size_of::<Reply>()
}

// SAFETY: caller holds the GIL and transfers one aligned native heap block
// of coffee_vm_reply_bytes(). Ownership lasts through release or reset.
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_vm_reply_register(
    block: NonNull<u8>,
) -> NonNull<MaybeUninit<BrewReply>> {
    let node = block.cast::<Reply>();
    unsafe {
        (*node.as_ptr()).next = REPLIES.0.get().replace(Some(node));
    }
    node.cast()
}

// SAFETY: caller holds the GIL and has finished using this reply. Use
// the registered pointer for deallocation, never an unknown argument.
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_vm_reply_release(payload: NonNull<MaybeUninit<BrewReply>>) {
    let mut link = REPLIES.0.get();
    unsafe {
        while let Some(node) = *link {
            let next = &raw mut (*node.as_ptr()).next;
            if node == payload.cast() {
                *link = *next;
                coffee_slot_free(node.cast());
                return;
            }
            link = next;
        }
    }
}

// SAFETY: only the VM port calls this while holding the GIL before
// deleting the old interpreter threads. A timeout requires a restart,
// never freeing storage a native command could still be writing.
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_machine_detach() -> bool {
    if !vm::quiesce() {
        return false;
    }
    unsafe {
        #[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
        crate::cpu_adapter::reset();
        let mut current = REPLIES.0.get().replace(None);
        while let Some(node) = current {
            current = (*node.as_ptr()).next;
            coffee_slot_free(node.cast());
        }
    }
    detach()
}
