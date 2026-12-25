//! Workspace queries collect all records under one radio lock. The
//! caller supplies a zeroed, detached report with no managed pointers.
use super::{lifecycle_adapter::manager, report::Report, start_adapter as port};

#[unsafe(no_mangle)]
extern "C" fn coffee_scale_report(timeout: i32, out: &mut Report) -> u32 {
    super::start::timeout(timeout);
    let heap = port::memory();
    out.internal = heap.internal;
    out.external = heap.external;
    manager(|owner| {
        out.read(owner);
        // SAFETY: owner_mux protects these disjoint records. Only copies
        // escape the lock. No allocator, clock or VM call is made inside.
        unsafe {
            out.tare = super::tare::adapter::locked(|tare| tare.view());
            (out.timer, out.timer_drops) = super::timer::adapter::summary();
            out.memory = port::stats();
            #[cfg(any(feature = "ble-diagnostics", not(target_arch = "xtensa")))]
            {
                (out.diagnostics.receive, out.diagnostics.link) =
                    super::diagnostics_adapter::summary();
            }
        }
    });
    out.age(port::now());
    (super::lifecycle::STARTUP_US / 1000) as u32
}

#[unsafe(no_mangle)]
#[inline(never)]
pub(crate) extern "C" fn coffee_ble_output_stop_snapshot(
    out: &mut crate::snapshots::Scale,
) -> bool {
    *out = manager(|owner| owner.control_view());
    true
}
