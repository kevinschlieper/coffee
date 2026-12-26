//! Synchronous board boundary. Snapshot writers finish before returning.
//! No operation can retain a borrow or call the task recursively.
use super::*;
#[cfg(any(target_arch = "xtensa", feature = "lifecycle-host"))]
pub(super) use crate::brew::recipes::delivery::brew_lifecycle;
#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
pub(super) use crate::brew::stop::read as stop_input_snapshot;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(super) use crate::pump::state::commands::{
    admit as pump_strength_auto_stop_admit, cancel as pump_strength_auto_stop_cancel,
    flush as brew_flush_override,
};
#[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
use core::ptr::NonNull;
use core::{
    cell::UnsafeCell,
    ffi::c_void,
    sync::atomic::{AtomicBool, Ordering},
};

#[cfg(any(target_arch = "xtensa", feature = "machine-events-host"))]
use crate::transport::capture::events_adapter::read as read_events;
use crate::transport::capture::{BATCH, Batch};
use core::mem::MaybeUninit;

pub(super) struct Events<'a>(Option<&'a mut MaybeUninit<Batch>>);

impl Events<'_> {
    pub(super) fn read(&mut self, cursor: u32) -> Option<&Batch> {
        read_events(cursor, BATCH, self.0.as_deref_mut()?)
    }
}

#[cfg(not(any(target_arch = "xtensa", feature = "machine-events-host")))]
fn read_events(cursor: u32, limit: u8, out: &mut MaybeUninit<Batch>) -> Option<&Batch> {
    if !coffee_data_plane_machine_events(cursor, limit, Some(out)) {
        return None;
    }
    // SAFETY: the isolated brew fixture initializes the whole batch on success.
    Some(unsafe { out.assume_init_ref() })
}

#[cfg(not(any(target_arch = "xtensa", feature = "signal-host")))]
type Session = [u8; 64];
#[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
type Shot = [u8; 33];

unsafe extern "C" {
    #[link_name = "coffee_brew_tick"]
    pub(super) safe fn now() -> u64;
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-events-host")))]
    safe fn coffee_data_plane_machine_events(
        cursor: u32,
        limit: u8,
        batch: Option<&mut MaybeUninit<Batch>>,
    ) -> bool;
    safe fn coffee_brew_wake_tick() -> u32;
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    fn coffee_boot_take_brew() -> *mut c_void;
    #[link_name = "coffee_brew_wait"]
    pub(super) safe fn wait(uptime: &mut u32) -> bool;
}
#[cfg(any(target_arch = "xtensa", feature = "signal-host"))]
pub(super) use crate::control::brew::{
    button_claim, button_release, button_renew, button_suppress, claim, cleaning_handoff,
    output_claim, output_program, output_release, output_renew, program, release, renew,
    session_renew, session_valid,
};
#[cfg(not(any(target_arch = "xtensa", feature = "signal-host")))]
unsafe extern "C" {
    #[link_name = "coffee_uart_brew_claim"]
    pub(super) safe fn claim(session: &Session, owner: u32, epoch: u32) -> bool;
    #[link_name = "coffee_uart_brew_program"]
    pub(super) safe fn program(
        session: &Session,
        owner: u32,
        epoch: u32,
        origin: u64,
        period: u32,
        on: u32,
    ) -> bool;
    #[link_name = "coffee_uart_brew_renew"]
    pub(super) safe fn renew(session: &Session, owner: u32, epoch: u32) -> bool;
    #[link_name = "coffee_uart_brew_release"]
    pub(super) safe fn release(session: &Session, owner: u32);
    #[link_name = "coffee_uart_brew_button_claim"]
    pub(super) safe fn button_claim(session: &Session, epoch: u32) -> bool;
    #[link_name = "coffee_uart_brew_button_suppress"]
    pub(super) safe fn button_suppress(session: &Session, epoch: u32) -> bool;
    #[link_name = "coffee_uart_brew_button_renew"]
    pub(super) safe fn button_renew(session: &Session, epoch: u32) -> bool;
    #[link_name = "coffee_uart_brew_button_release"]
    pub(super) safe fn button_release(session: &Session);
    #[link_name = "coffee_uart_brew_output_claim"]
    pub(super) safe fn output_claim(session: &Session, epoch: u32) -> bool;
    #[link_name = "coffee_uart_brew_output_program"]
    pub(super) safe fn output_program(
        session: &Session,
        epoch: u32,
        pump: bool,
        valve: bool,
    ) -> bool;
    #[link_name = "coffee_uart_brew_output_renew"]
    pub(super) safe fn output_renew(session: &Session, epoch: u32) -> bool;
    #[link_name = "coffee_uart_brew_output_release"]
    pub(super) safe fn output_release(session: &Session);
    #[link_name = "coffee_uart_brew_cleaning_handoff"]
    pub(super) safe fn cleaning_handoff(session: &Session, epoch: u32) -> bool;
    #[link_name = "coffee_uart_brew_session_valid"]
    pub(super) safe fn session_valid(session: &Session) -> bool;
    #[link_name = "coffee_uart_brew_session_renew"]
    pub(super) safe fn session_renew(session: &Session, epoch: u32) -> bool;
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(super) use crate::scale::coffee_ble_output_stop_snapshot as ble_output_stop_snapshot;

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(super) use crate::brew::read::{brew_input, brew_request_snapshot, brew_runtime_snapshot};

unsafe extern "C" {
    #[cfg(not(any(target_arch = "xtensa", feature = "workspace-host")))]
    #[link_name = "coffee_data_plane_stop_input_snapshot"]
    pub(super) safe fn stop_input_snapshot(generation: u32, dest: &mut StopInput) -> bool;
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    #[link_name = "coffee_ble_output_stop_snapshot"]
    pub(super) safe fn ble_output_stop_snapshot(dest: &mut Scale) -> bool;
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    #[link_name = "coffee_data_plane_brew_runtime_snapshot"]
    pub(super) safe fn brew_runtime_snapshot(dest: &mut Snapshot) -> bool;
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    #[link_name = "coffee_data_plane_brew_request_snapshot"]
    pub(super) safe fn brew_request_snapshot(dest: &mut Request);
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    #[link_name = "coffee_data_plane_brew_input"]
    pub(super) safe fn brew_input(dest: &mut Signals) -> bool;
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    #[link_name = "coffee_data_plane_brew_flush_override"]
    pub(super) safe fn brew_flush_override(active: bool) -> bool;
    #[cfg(not(any(target_arch = "xtensa", feature = "lifecycle-host")))]
    #[link_name = "coffee_data_plane_brew_lifecycle"]
    pub(super) safe fn brew_lifecycle(
        kind: u8,
        at: u64,
        status: u8,
        close: u8,
        reason: Option<&[u8; 64]>,
    ) -> bool;
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    #[link_name = "coffee_data_plane_pump_strength_auto_stop_admit"]
    pub(super) safe fn pump_strength_auto_stop_admit(
        shot: &Shot,
        owner: u32,
        generation: u32,
        epoch: u32,
        at: u64,
    ) -> bool;
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    #[link_name = "coffee_data_plane_pump_strength_auto_stop_cancel"]
    pub(super) safe fn pump_strength_auto_stop_cancel(
        shot: &Shot,
        owner: u32,
        generation: u32,
        epoch: u32,
    ) -> bool;
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    fn coffee_data_plane_brew_pump_decision_step(
        scratch: *mut c_void,
        input: &Snapshot,
        out: &mut PumpDecision,
    ) -> bool;
}

pub(super) fn brew_pump_decision_step<'a>(
    scratch: &'a mut Scratch,
    input: &Snapshot,
) -> Option<&'a PumpDecision> {
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    {
        scratch.simulated = PumpDecision::EMPTY;
        let ok = unsafe {
            coffee_data_plane_brew_pump_decision_step(
                scratch.workspace.as_ptr().cast(),
                input,
                &mut scratch.simulated,
            )
        };
        ok.then_some(&scratch.simulated)
    }
    #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
    scratch.step(input)
}

pub(super) use super::mail_adapter::{
    arm, coffee_brew_runtime_epoch as epoch, disarm, publish, take_command,
};

#[cfg(feature = "brew-host")]
unsafe extern "C" {
    fn test_pid_step(pid: &mut Pid, config: &Config, input: &Input, out: &mut Output) -> i32;
    fn test_pid_reset(pid: &mut Pid);
}

pub(super) fn pid_step(pid: &mut Pid, config: &Config, input: &Input, out: &mut Output) -> i32 {
    #[cfg(feature = "brew-host")]
    unsafe {
        test_pid_step(pid, config, input, out)
    }
    #[cfg(not(feature = "brew-host"))]
    match pid.step(config, input) {
        Ok(value) => {
            *out = value;
            0
        }
        Err(code) => code,
    }
}

pub(super) fn reset(pid: &mut Pid) {
    #[cfg(feature = "brew-host")]
    unsafe {
        test_pid_reset(pid)
    }
    #[cfg(not(feature = "brew-host"))]
    {
        *pid = Pid::EMPTY;
    }
}

struct Task {
    runtime: Runtime,
    work: Work,
}

impl Task {
    const NEW: Self = Self {
        runtime: Runtime::EMPTY,
        work: Work {
            input: Snapshot::EMPTY,
            stop: StopInput::EMPTY,
        },
    };
}

struct Slot(UnsafeCell<Task>);
// The sole entry checks out the storage once, before the first turn.
// The embedded worker never releases it or exports a pointer to it.
unsafe impl Sync for Slot {}
static ACTIVE: AtomicBool = AtomicBool::new(false);
static TASK: Slot = Slot(UnsafeCell::new(Task::NEW));

#[unsafe(no_mangle)]
// SAFETY: the creating task transfers a unique batch allocation for the
// worker lifetime. A host turn releases its loan before the next turn.
pub unsafe extern "C" fn coffee_brew_task(events: *mut c_void) {
    if ACTIVE.swap(true, Ordering::Acquire) {
        return;
    }
    let task = unsafe { &mut *TASK.0.get() };
    // SAFETY: the launcher transfers the batch exclusively to this task.
    // The host can lend a different block for the next invocation. Never
    // save the loan in TASK, even on a failed workspace checkout.
    let events = Events(unsafe { events.cast::<MaybeUninit<Batch>>().as_mut() });
    let wake = coffee_brew_wake_tick();
    #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
    let scratch = {
        let Some(workspace) = crate::boot_adapter::take_brew() else {
            ACTIVE.store(false, Ordering::Release);
            return;
        };
        task.runtime.initialize("awaiting_configuration");
        workspace
    };
    #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
    let scratch = &mut Scratch {
        workspace: match NonNull::new(unsafe { coffee_boot_take_brew() }) {
            Some(handle) => handle,
            None => {
                ACTIVE.store(false, Ordering::Release);
                return;
            }
        },
        simulated: PumpDecision::EMPTY,
    };
    task.runtime.run(&mut task.work, scratch, events, wake);
    #[cfg(any(feature = "brew-host", feature = "machine-host"))]
    ACTIVE.store(false, Ordering::Release);
}

#[cfg(feature = "brew-host")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_brew_host_reset(
    task: core::ptr::NonNull<c_void>,
    mutex: core::ptr::NonNull<c_void>,
) {
    // Host fixture calls are serialized, between individual task turns.
    unsafe { mail_adapter::reset(mail_adapter::Worker::fixture(task, mutex)) };
    let task = unsafe { &mut *TASK.0.get() };
    // The reference fixture resets the session but keeps configured steam gains.
    let gains = task.runtime.steam_config;
    *task = Task::NEW;
    task.runtime.steam_config = gains;
    task.runtime.initialize("host_test_stock");
    publish(&task.runtime.status);
    reset(&mut task.runtime.pid);
}

#[cfg(feature = "brew-host")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_brew_host_model() -> *mut Model {
    // The fixture only borrows a model between turns. Never cache this
    // pointer across Rust's next exclusive borrow of the task.
    unsafe { &raw mut (*TASK.0.get()).runtime.thermal_model }
}

#[cfg(feature = "brew-host")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coffee_brew_host_projections() -> u32 {
    unsafe { (*TASK.0.get()).runtime.thermal_projection_calculations }
}
