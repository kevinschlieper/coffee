//! One control mutex for the native owners and workers. A control
//! reference cannot escape the closure or survive release of the lock.
use super::{Core, RequestLedger, storage_adapter};
use core::{ffi::c_void, ptr::NonNull};
unsafe extern "C" {
    fn coffee_signal_take(mutex: NonNull<c_void>) -> bool;
    fn coffee_signal_give(mutex: NonNull<c_void>);
    #[cfg(not(target_arch = "xtensa"))]
    fn coffee_uart_lock_state(enter: bool);
    #[cfg(not(any(target_arch = "xtensa", feature = "requests-host")))]
    #[link_name = "coffee_signal_begin"]
    pub(super) safe fn reserve(mask: u8) -> bool;
    #[cfg(not(any(target_arch = "xtensa", feature = "requests-host")))]
    #[link_name = "coffee_signal_settle"]
    pub(super) safe fn settle(mask: u8) -> bool;
    #[cfg(not(any(target_arch = "xtensa", feature = "requests-host")))]
    #[link_name = "coffee_signal_end"]
    pub(super) safe fn finish(mask: u8) -> bool;
    #[cfg(any(target_arch = "xtensa", feature = "requests-host"))]
    #[link_name = "coffee_control_wait_tick"]
    pub(super) safe fn wait_tick();
    #[link_name = "coffee_brew_tick"]
    pub(super) safe fn now() -> u64;
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    #[link_name = "coffee_data_plane_pump_strength_startup_notify"]
    pub(super) safe fn notify();
    #[link_name = "coffee_brew_runtime_epoch"]
    pub(super) safe fn epoch() -> u32;
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(super) use crate::boot_adapter::notify_pump as notify;

#[cfg(any(target_arch = "xtensa", feature = "requests-host"))]
pub(crate) use super::barrier::{finish, reserve, settle};
#[cfg(all(not(target_arch = "xtensa"), feature = "requests-host"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_control_settle(mask: u8) -> bool {
    settle(mask)
}

#[cfg(any(target_arch = "xtensa", feature = "pump-api-host"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_uart_startup_prime_cancel() {
    super::brew::cancel_prime();
}

pub(super) fn locked<T>(publish: bool, action: impl FnOnce(&mut Core) -> T) -> Option<T> {
    transaction(|core, _| (action(core), publish))
}

#[inline(always)]
pub(crate) fn transaction<T>(
    action: impl FnOnce(&mut Core, &mut RequestLedger) -> (T, bool),
) -> Option<T> {
    let mutex = storage_adapter::mutex()?;
    // SAFETY: boot installed the same permanent mutex used by both
    // directional workers. No reference survives route publication.
    unsafe {
        if !coffee_signal_take(mutex) {
            return None;
        }
        let result = storage_adapter::apply(
            #[cfg(not(target_arch = "xtensa"))]
            |enter| coffee_uart_lock_state(enter),
            action,
        );
        coffee_signal_give(mutex);
        result
    }
}

#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
#[cfg_attr(not(target_arch = "xtensa"), unsafe(no_mangle))]
pub(crate) extern "C" fn coffee_control_reset() -> bool {
    use super::Reset;
    transaction(|core, ledger| {
        core.clear();
        ledger.clear();
        ((), true)
    })
    .is_some()
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_control_sync() -> bool {
    locked(true, |_| ()).is_some()
}

#[cfg(all(not(target_arch = "xtensa"), feature = "workspace-host"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_prime_claim(timeout: u32, out: &mut u32) -> bool {
    super::prime_lease::claim(timeout, out)
}

// A standalone host witness drives individual operations between simulated
// lock acquisitions. The firmware calls the typed owner directly.
#[cfg(all(
    feature = "signal-host",
    not(any(
        target_arch = "xtensa",
        feature = "brew-host",
        feature = "machine-host"
    ))
))]
mod witness {
    use super::super::{brew, copy_id, name};
    macro_rules! invoke {
        ($entry:ident,$method:ident $(,$arg:ident:$ty:ty)*) => {
            #[unsafe(no_mangle)]
            unsafe extern "C" fn $entry(id:*const u8,$($arg:$ty),*) -> bool {
                let Some(bytes)=(unsafe{name(&id,64)}) else {return false;};
                let mut session=[0;64];
                copy_id(&mut session,bytes);
                brew::$method(&session,$($arg),*)
            }
        };
    }
    invoke!(coffee_uart_brew_claim,claim,owner:u32,epoch:u32);
    invoke!(coffee_uart_brew_program,program,owner:u32,epoch:u32,origin:u64,period:u32,on:u32);
    invoke!(coffee_uart_brew_session_valid, session_valid);
    invoke!(coffee_uart_brew_session_renew,session_renew,epoch:u32);
    invoke!(coffee_uart_brew_renew,renew,owner:u32,epoch:u32);
    invoke!(coffee_uart_brew_button_claim,button_claim,epoch:u32);
    invoke!(coffee_uart_brew_button_suppress,button_suppress,epoch:u32);
    invoke!(coffee_uart_brew_button_renew,button_renew,epoch:u32);
    invoke!(coffee_uart_brew_output_claim,output_claim,epoch:u32);
    invoke!(coffee_uart_brew_output_program,output_program,epoch:u32,pump:bool,valve:bool);
    invoke!(coffee_uart_brew_output_renew,output_renew,epoch:u32);
    invoke!(coffee_uart_brew_cleaning_handoff,cleaning_handoff,epoch:u32);

    #[unsafe(no_mangle)]
    unsafe extern "C" fn coffee_uart_brew_release(id: *const u8, owner: u32) {
        let Some(bytes) = (unsafe { name(&id, 64) }) else {
            return;
        };
        let mut session = [0; 64];
        copy_id(&mut session, bytes);
        match owner {
            crate::snapshots::BREW_BUTTON_OWNER_ID => brew::button_release(&session),
            crate::snapshots::BREW_OUTPUT_OWNER_ID => brew::output_release(&session),
            _ => brew::release(&session, owner),
        }
    }
}
