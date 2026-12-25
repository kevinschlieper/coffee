//! Rust takes owner_mux for callbacks and workspace operations.
//! Only values are copied out. A timer or NimBLE call never holds a loan.
#[cfg(not(target_arch = "xtensa"))]
mod discovery;
mod probe;
use super::lifecycle::Owner;
#[cfg(not(target_arch = "xtensa"))]
use super::lifecycle::{STARTUP_US, Snapshot};
use core::cell::UnsafeCell;
#[cfg(not(target_arch = "xtensa"))]
use core::mem::MaybeUninit;

// One borrow under owner_mux covers the link, its commands and all
// diagnostic metadata. A trace payload loan refers to separate PSRAM.
pub(super) struct Radio {
    #[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
    pub memory: super::start::Memory,
    #[cfg(any(not(target_arch = "xtensa"), feature = "ble-diagnostics"))]
    pub diagnostics: super::diagnostics_adapter::State,
    #[cfg(any(not(target_arch = "xtensa"), feature = "ble-diagnostics"))]
    pub trace: super::trace::Trace,
    pub lifecycle: Owner,
    pub timer: super::timer::Owner,
    pub events: super::timer::Queue,
    pub tare: super::tare::Tare,
}

struct State(UnsafeCell<Radio>);
// SAFETY: all accesses occur under the BLE owner lock. The single-threaded
// host replay uses these same entry points with ordered platform callbacks.
unsafe impl Sync for State {}
static STATE: State = State(UnsafeCell::new(Radio {
    #[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
    memory: super::start::Memory::EMPTY,
    #[cfg(any(not(target_arch = "xtensa"), feature = "ble-diagnostics"))]
    diagnostics: super::diagnostics_adapter::State::EMPTY,
    #[cfg(any(not(target_arch = "xtensa"), feature = "ble-diagnostics"))]
    trace: super::trace::Trace::empty(super::trace_adapter::EMPTY),
    lifecycle: Owner::NEW,
    timer: super::timer::Owner::IDLE,
    events: super::timer::Queue::EMPTY,
    tare: super::tare::Tare::IDLE,
}));

// SAFETY: the caller holds owner_mux and has no other loan of these fields.
pub(super) unsafe fn borrowed<T>(f: impl FnOnce(&mut Radio) -> T) -> T {
    f(unsafe { &mut *STATE.0.get() })
}

#[cfg(not(target_arch = "xtensa"))]
unsafe fn locked<T>(f: impl FnOnce(&mut Owner) -> T) -> T {
    unsafe { borrowed(|radio| f(&mut radio.lifecycle)) }
}

#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
pub(super) fn access<T>(f: impl FnOnce(&mut Radio) -> T) -> T {
    unsafe extern "C" {
        fn coffee_scale_lifecycle_enter();
        fn coffee_scale_leave();
    }
    // SAFETY: the exclusive loan ends before release. Driver calls
    // under this lock are limited to the non-reentrant queue handoff.
    unsafe {
        coffee_scale_lifecycle_enter();
        let value = borrowed(f);
        coffee_scale_leave();
        value
    }
}

#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
pub(super) fn manager<T>(f: impl FnOnce(&mut Owner) -> T) -> T {
    access(|radio| f(&mut radio.lifecycle))
}

// Only the isolated, single-threaded codec harness has no RTOS lock.
// SAFETY: that harness must serialize callers. Real callbacks and the
// complete host runtime always enter the same lock as the manager.
#[cfg(any(not(target_arch = "xtensa"), feature = "ble-diagnostics"))]
pub(super) unsafe fn diagnostic<T>(f: impl FnOnce(&mut Radio) -> T) -> T {
    #[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
    {
        access(f)
    }
    #[cfg(not(any(target_arch = "xtensa", feature = "scale-host")))]
    unsafe {
        borrowed(f)
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_snapshot_locked(out: &mut MaybeUninit<Snapshot>) {
    out.write(unsafe { locked(|o| o.view) });
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_scale_startup_timeout_us() -> u64 {
    STARTUP_US
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_begin_attempt_locked(generation: u32) -> bool {
    unsafe { locked(|o| o.begin_attempt(generation)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_link_diag_current_locked(
    handle: u16,
    generation: u32,
    pending: bool,
) -> bool {
    unsafe { locked(|o| o.diagnostic_current(handle, generation, pending)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_pending_locked(generation: u32) -> bool {
    unsafe { locked(|o| o.current(generation)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_take_connection_attempt_locked(
    generation: u32,
    success: bool,
) -> bool {
    unsafe { locked(|o| o.take(generation, success)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_state_locked() -> u32 {
    unsafe { locked(|o| o.view.status.state) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_request_start_locked(now: u64) -> bool {
    unsafe { locked(|o| o.request(now)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_start_error_locked(error: i32, now: u64) {
    unsafe { locked(|o| o.start_error(error, now)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_remaining_locked(now: u64) -> u64 {
    unsafe { locked(|o| o.remaining(now)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_begin_activation_locked(now: u64) -> bool {
    unsafe { locked(|o| o.begin(now)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_host_allowed_locked() -> bool {
    unsafe { locked(|o| o.host_allowed()) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_nimble_init_result_locked(
    result: i32,
    now: u64,
) -> bool {
    unsafe { locked(|o| o.result(false, result, now)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_host_task_result_locked(result: i32, now: u64) -> bool {
    unsafe { locked(|o| o.result(true, result, now)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_on_sync_locked(now: u64) -> bool {
    unsafe { locked(|o| o.sync(now)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_discovery_locked(stage: u32, now: u64) {
    unsafe { locked(|o| o.discovery(stage, now)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_expire_startup_locked(now: u64, error: i32) -> bool {
    unsafe { locked(|o| o.expire(now, error)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_fail_locked(stage: u32, error: i32) {
    unsafe { locked(|o| o.fail(stage, error)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_transition_locked(
    next: u32,
    stage: u32,
    now: u64,
) -> bool {
    unsafe { locked(|o| o.transition(next, stage, now)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_reconnect_locked(error: i32, now: u64) -> bool {
    unsafe { locked(|o| o.reconnect(error, now)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_schedule_reconnect_retry_us_locked(now: u64) -> u64 {
    unsafe { locked(|o| o.schedule(now)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_cancel_retry_locked() {
    unsafe { locked(|o| o.cancel()) }
}

#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
pub(super) fn scan_due(now: u64) -> bool {
    access(|radio| {
        #[cfg(any(feature = "ble-diagnostics", feature = "scale-host"))]
        radio.trace.expire(now);
        radio.lifecycle.due(now)
    })
}

#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
pub(super) fn deadline() -> u64 {
    access(|radio| {
        let next = radio
            .lifecycle
            .deadline()
            .min(radio.tare.deadline())
            .min(radio.timer.wake_deadline());
        #[cfg(any(feature = "ble-diagnostics", feature = "scale-host"))]
        let next = next.min(radio.trace.deadline().unwrap_or(u64::MAX));
        next
    })
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_retry_deadline_locked() -> u64 {
    unsafe { locked(|o| o.deadline()) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_take_retry_locked(now: u64) -> bool {
    unsafe { locked(|o| o.due(now)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_lifecycle_reset_host() {
    unsafe { locked(|o| *o = Owner::NEW) }
}

// The parity runner feeds each state pair to the production transition.
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_scale_lifecycle_transition(
    view: &mut super::lifecycle::Status,
    next: u32,
    stage: u32,
) -> bool {
    view.transition(next, stage)
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_missed_locked(advertisement: bool, at: u64) {
    unsafe { locked(|o| o.losses.missed(advertisement, at)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_drops_locked(
    callbacks: &mut MaybeUninit<u32>,
    advertisements: &mut MaybeUninit<u32>,
) {
    unsafe {
        locked(|o| {
            callbacks.write(o.losses.callbacks);
            advertisements.write(o.losses.advertisements);
        })
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_detach_losses_locked(
    cursor: &mut u32,
    first: &mut u64,
    last: &mut u64,
) {
    unsafe { locked(|o| o.losses.detach(cursor, first, last)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_link_locked() -> super::lifecycle::link::View {
    unsafe { locked(|o| o.link_view()) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_sample_locked(out: &mut MaybeUninit<super::Snapshot>) {
    out.write(unsafe { locked(|o| o.snapshot()) });
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_finish_connection_locked(
    handle: u16,
    generation: u32,
    success: bool,
) -> bool {
    unsafe { locked(|o| o.finish_connection(handle, generation, success)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_record_mtu_locked(
    handle: u16,
    generation: u32,
    channel: u16,
    att: u16,
    mtu: u16,
    received: u64,
) -> bool {
    unsafe { locked(|o| o.record_mtu(handle, generation, channel, att, mtu, received)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_peer_mtu_locked(
    handle: u16,
    generation: u32,
    att: u16,
    observed: &mut MaybeUninit<u64>,
) -> u16 {
    let (mtu, at) = unsafe { locked(|o| o.link.peer_mtu(handle, generation, att)) };
    observed.write(at);
    mtu
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_fence_locked(handle: u16, generation: u32) -> bool {
    unsafe { locked(|o| o.link.fence(handle, generation)) }
}

#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
// Finish cancellation and history recording before the manager reports
// the detached peer or starts recovery.
#[inline(never)]
pub(super) fn disconnect(link: &crate::snapshots::RadioLink) -> bool {
    access(|radio| {
        let accepted = radio.lifecycle.disconnected(
            link.connection,
            link.generation,
            link.status,
            &mut radio.timer,
        );
        #[cfg(any(
            all(target_arch = "xtensa", feature = "ble-diagnostics"),
            feature = "scale-host"
        ))]
        if accepted {
            radio
                .diagnostics
                .complete(super::diagnostics::DISCONNECT, link);
        }
        accepted
    })
}

#[cfg(any(
    all(target_arch = "xtensa", feature = "ble-diagnostics"),
    feature = "scale-host"
))]
pub(super) fn termination_failed(link: &crate::snapshots::RadioLink) {
    access(|radio| {
        if radio
            .lifecycle
            .diagnostic_current(link.connection, link.generation, false)
        {
            radio
                .diagnostics
                .complete(super::diagnostics::FAILURE, link);
        }
    })
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_disconnected_locked(
    handle: u16,
    generation: u32,
    status: i32,
) -> bool {
    // Both records share owner_mux. The delayed GAP event must match
    // the live generation before either record can change.
    unsafe {
        borrowed(|radio| {
            radio
                .lifecycle
                .disconnected(handle, generation, status, &mut radio.timer)
        })
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_recover_locked(
    error: i32,
    now: u64,
    retry: bool,
) -> super::lifecycle::link::Recovery {
    unsafe { locked(|o| o.recover_link(error, now, retry)) }
}

#[cfg(not(target_arch = "xtensa"))]
use crate::snapshots::RadioHandles;

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_handles_locked(handles: &RadioHandles) {
    unsafe { locked(|o| o.update_handles(handles)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_ready_locked(received: u64) -> u16 {
    unsafe { locked(|o| o.link.stream_ready(received)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_gatt_status_locked(
    handles: &mut MaybeUninit<RadioHandles>,
    ready: &mut MaybeUninit<u64>,
) -> u8 {
    let (phase, values, since) = unsafe { locked(|o| o.link.status()) };
    handles.write(values);
    ready.write(since);
    phase as u8
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_timer_link_locked() -> super::timer::Link {
    unsafe { locked(|o| o.timer_link()) }
}

#[cfg(any(not(target_arch = "xtensa"), feature = "ble-diagnostics"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_ingress(connection: u16, attribute: u16) {
    unsafe { diagnostic(|radio| radio.lifecycle.ingress(connection, attribute)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_scale_notifications_locked(
    out: &mut MaybeUninit<super::lifecycle::notification::Counters>,
) {
    out.write(unsafe { locked(|o| o.notifications) });
}

// Recheck the live connection with the command owner under the same lock.
// No queue, recorder or NimBLE service is invoked while these loans exist.
#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
pub(super) fn timer_reply(link: &crate::snapshots::RadioLink) {
    access(|radio| radio.lifecycle.timer_reply(link, &mut radio.timer))
}

#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
pub(super) fn tare_reply(link: &crate::snapshots::RadioLink) -> Option<super::Event> {
    let (view, delivered) = access(|radio| radio.lifecycle.tare_reply(link, &mut radio.tare))?;
    Some(super::publication::tare_receipt(
        &view,
        delivered,
        link.received_us,
    ))
}

#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
pub(super) fn recover(error: i32, now: u64, invalid: i32) -> Option<(u16, u32)> {
    use super::lifecycle::link::Recovery;
    access(|radio| {
        let before = radio.lifecycle.link_view();
        let action = radio.lifecycle.recover_link(error, now, true);
        if matches!(action, Recovery::Terminate | Recovery::Wait) {
            let status = if error == 0 { invalid } else { error };
            // Revoke the old generation before requesting termination.
            super::timer::coffee_bookoo_timer_connection_lost(
                Some(&mut radio.timer),
                before.generation,
                status,
            );
        }
        matches!(action, Recovery::Terminate).then_some((before.handle, before.generation))
    })
}

#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
pub(super) fn write_pending() -> bool {
    access(|radio| super::timer::coffee_bookoo_timer_write_pending(Some(&radio.timer)))
}

#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
pub(super) fn start_probe(kind: u32, id: u32, error: i32) -> Option<super::lifecycle::link::View> {
    access(|radio| {
        radio
            .lifecycle
            .probe_start(kind, id, !radio.tare.busy(), error)
    })
}

#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
pub(super) fn timer_turn(turn: &mut crate::snapshots::RadioTurn, write: bool) -> u8 {
    // Queue send copies the request without waiting or reentering Rust.
    access(|radio| {
        super::timer::service(
            &radio.lifecycle,
            &mut radio.timer,
            &mut radio.events,
            &mut radio.tare,
            turn,
            write,
            |id| super::client_adapter::send(&crate::snapshots::RadioRequest::tare(id, true)),
        )
    })
}

#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
pub(super) fn write_error(generation: u32, command: u8, status: i32, now: u64) {
    access(|radio| {
        super::timer::receipt(&mut radio.timer, generation, 0, None, command, status, now);
    })
}

#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
pub(super) fn submit_tare(
    turn: &mut crate::snapshots::RadioTurn,
) -> Option<crate::snapshots::TareView> {
    access(|state| {
        let radio = state.lifecycle.link_view();
        if !radio.ready || !radio.connected || radio.command == 0 {
            return None;
        }
        let view = state.tare.submit(turn.link.request_id, turn.now_us)?;
        turn.link.connection = radio.handle;
        turn.link.generation = radio.generation;
        turn.link.value = radio.command;
        turn.payload = view.payload;
        Some(view)
    })
}

#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
pub(super) fn timer_expired(now: u64) -> bool {
    access(|radio| super::timer::coffee_bookoo_timer_expire(Some(&mut radio.timer), now))
}

#[cfg(any(target_arch = "xtensa", feature = "scale-host"))]
pub(super) fn overrun(status: i32) -> bool {
    access(|radio| {
        if !radio.lifecycle.losses.take_overrun() {
            return false;
        }
        // Preserve the detached loss interval for the recorder.
        radio.lifecycle.overrun(&mut radio.timer, status);
        true
    })
}
