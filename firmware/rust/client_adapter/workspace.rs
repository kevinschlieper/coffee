//! Only the workspace port calls these entries. The binding supplies
//! initialized fixed-size strings on its own stack for the entire call.
use super::{Client, Id};
pub(crate) use crate::brew::stop::{begin, invalidate, read};
use crate::control::{Core, RequestLedger};
#[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
use core::ffi::c_void;

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) use crate::brew::{revoke, start_brew, submit_reset};

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) use crate::boot_adapter::coffee_data_plane_start as start_data;

unsafe extern "C" {
    fn coffee_uart_lock_state(enter: bool);
    fn coffee_workspace_firmware() -> *const core::ffi::c_char;
    fn coffee_workspace_transport() -> *const core::ffi::c_char;
    #[link_name = "coffee_workspace_booted"]
    pub(crate) safe fn booted() -> bool;
    #[link_name = "coffee_brew_tick"]
    pub(crate) safe fn clock() -> u64;
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    fn coffee_brew_runtime_revoke(
        id: &crate::client::Session,
        reason: *const u8,
        source: *const u8,
    );
    #[link_name = "coffee_workspace_wake_retry"]
    pub(crate) safe fn wake_retry();
    #[link_name = "coffee_workspace_wake_owner"]
    pub(crate) safe fn wake_owner();
    #[link_name = "coffee_uart_wake_stop"]
    pub(crate) safe fn wake_stop(fault: bool);
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    fn coffee_brew_runtime_command(
        input: &crate::snapshots::Command,
        wait_ms: u32,
        status: *mut c_void,
        revoked: *mut c_void,
    ) -> u32;
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    #[link_name = "coffee_data_plane_start"]
    pub(crate) safe fn start_data() -> bool;
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    #[link_name = "coffee_brew_runtime_start"]
    pub(crate) safe fn start_brew(task_create_failed: &mut bool) -> bool;
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    #[link_name = "coffee_data_plane_release_pump_control"]
    pub(crate) safe fn release();
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) use crate::pump::state::commands::release;

pub(crate) use crate::control::signal_adapter::settle;

pub(crate) fn locked<T>(op: impl FnOnce(&mut Client) -> T) -> T {
    // SAFETY: all readers use the same state lock and no borrow escapes.
    unsafe { coffee_uart_lock_state(true) };
    let value = unsafe { super::locked(op) };
    unsafe { coffee_uart_lock_state(false) };
    value
}

pub(crate) use crate::transport::profile_adapter::hardware::revision as profile;
pub(crate) fn with_run<T>(op: impl FnOnce(&mut Client, &mut crate::transport::run::Run) -> T) -> T {
    // SAFETY: locked takes the same UART state lock for both disjoint slots.
    locked(|client| unsafe { crate::transport::run_adapter::locked(|run| op(client, run)) })
}

pub(crate) fn running() -> bool {
    with_run(|client, run| client.running(run))
}

#[unsafe(no_mangle)]
extern "C" fn coffee_uart_copy_current_stop_input(
    out: Option<&mut crate::snapshots::StopInput>,
) -> bool {
    out.is_some_and(crate::client::workspace::read_stop_input)
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_uart_commit_run() -> bool {
    crate::client::workspace::commit()
}
pub(crate) fn stop(code: u8) -> u32 {
    // SAFETY: stop takes disjoint, short loans of run and traffic only.
    unsafe { coffee_uart_lock_state(true) };
    let generation = unsafe { crate::transport::run_adapter::coffee_uart_run_stop_locked(code) };
    unsafe { coffee_uart_lock_state(false) };
    generation
}

#[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
pub(crate) fn submit_reset(input: &crate::snapshots::Command, wait_ms: u32) -> u32 {
    // The standalone workspace witness supplies a synchronous brew endpoint.
    unsafe {
        coffee_brew_runtime_command(input, wait_ms, core::ptr::null_mut(), core::ptr::null_mut())
    }
}

#[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
pub(crate) fn revoke(
    id: &crate::client::Session,
    reason: &core::ffi::CStr,
    source: &core::ffi::CStr,
) {
    // SAFETY: the terminated ID came from the admitted control session.
    // The brew port copies each string before returning.
    unsafe { coffee_brew_runtime_revoke(id, reason.as_ptr().cast(), source.as_ptr().cast()) }
}

#[cfg(not(target_arch = "xtensa"))]
#[inline(never)]
#[unsafe(no_mangle)]
pub(crate) extern "C" fn coffee_uart_stop_workers(code: u8) {
    crate::client::workspace::stop_workers(code);
}

pub(crate) fn bind(id: &Id) {
    // SAFETY: the two revision strings are firmware constants. Both
    // fixed-size IDs are bounded even if a terminator is missing.
    use core::ffi::CStr;
    let (firmware, transport) = unsafe {
        (
            CStr::from_ptr(coffee_workspace_firmware()).to_bytes(),
            CStr::from_ptr(coffee_workspace_transport()).to_bytes(),
        )
    };
    crate::identity_adapter::bind([
        id.split(|&v| v == 0).next().unwrap_or_default(),
        profile().split(|&v| v == 0).next().unwrap_or_default(),
        firmware,
        transport,
    ]);
}

pub(crate) fn control(clear: impl FnOnce(&mut Core, &mut RequestLedger) -> bool) -> bool {
    crate::control::signal_adapter::transaction(|core, ledger| {
        let cleared = clear(core, ledger);
        (cleared, cleared)
    })
    .unwrap_or(false)
}
pub(crate) fn retire() -> bool {
    // SAFETY: the command ledger is also protected by the UART state lock.
    unsafe { coffee_uart_lock_state(true) };
    let result = unsafe { crate::transport::with_commands_locked(|commands| commands.detach()) };
    unsafe { coffee_uart_lock_state(false) };
    result
}

#[unsafe(no_mangle)]
extern "C" fn coffee_machine_attach(id: &Id, expected: &Id) -> u8 {
    crate::client::workspace::attach(id, expected)
}
