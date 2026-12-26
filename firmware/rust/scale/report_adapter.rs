//! Workspace queries collect all records under one radio lock. The
//! caller supplies a zeroed, detached report with no managed pointers.
use super::{
    lifecycle_adapter::{access, manager},
    report::Report,
    start_adapter as port,
};

#[unsafe(no_mangle)]
extern "C" fn coffee_scale_report(timeout: i32, out: &mut Report) -> u32 {
    super::start::timeout(timeout);
    let heap = port::memory();
    out.internal = heap.internal;
    out.external = heap.external;
    access(|radio| {
        out.read(&radio.lifecycle);
        out.tare = radio.tare.view();
        (out.timer, out.timer_drops) = radio.timer.summary(&radio.events);
        out.memory = radio.memory;
        #[cfg(any(feature = "ble-diagnostics", not(target_arch = "xtensa")))]
        {
            (out.diagnostics.receive, out.diagnostics.link) = radio.diagnostics.summary();
        }
    });
    out.age(port::now());
    (super::lifecycle::STARTUP_US / 1000) as u32
}

#[inline(never)]
pub(crate) fn stop_snapshot(out: &mut crate::snapshots::Scale) -> bool {
    *out = manager(|owner| owner.control_view());
    true
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_ble_output_stop_snapshot(out: &mut crate::snapshots::Scale) -> bool {
    stop_snapshot(out)
}
