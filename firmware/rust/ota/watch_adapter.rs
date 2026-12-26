use super::{
    record::Id,
    record_adapter::embedded,
    usb::{Authority, trial},
    watch::Watch,
};
use core::ffi::c_void;
static WATCH: Watch = Watch::new();

// Separate operations prevent a hold or delay from acquiring the
// authority to reset the board. Leave the logger before entering IDF
// shutdown, including when stdout is unbuffered.
unsafe extern "C" {
    safe fn coffee_watch_clock() -> u64;
    safe fn coffee_watch_spawn() -> bool;
    safe fn coffee_watch_wait(ms: u32);
    safe fn coffee_watch_delete();
    safe fn coffee_watch_refused();
    safe fn coffee_watch_expired();
    safe fn esp_restart();
}

pub(super) fn clock() -> u64 {
    coffee_watch_clock()
}
pub(super) fn spawn() -> bool {
    coffee_watch_spawn()
}
pub(super) fn wait(ms: u32) {
    coffee_watch_wait(ms);
}
pub(super) fn finish() {
    coffee_watch_delete();
}
pub(super) fn refused() {
    coffee_watch_refused();
}
pub(super) fn expired() {
    coffee_watch_expired();
}
pub(super) fn record(elapsed: u32, limit: u32) {
    crate::retained::timeout::record(elapsed, limit);
}
#[inline(always)]
pub(super) fn restart() {
    esp_restart();
}

#[unsafe(no_mangle)]
extern "C" fn coffee_ota_watchdog_start() {
    WATCH.start()
}
#[unsafe(no_mangle)]
extern "C" fn coffee_watch_task(_: *mut c_void) {
    WATCH.run()
}
unsafe extern "C" {
    fn coffee_watch_running(main: &mut bool) -> u8;
    safe fn coffee_watch_release() -> *const u8;
    safe fn coffee_watch_announce();
}
pub(super) fn running() -> (bool, super::Boot) {
    let mut main = false;
    let state = unsafe { coffee_watch_running(&mut main) };
    (main, state.into())
}
pub(super) fn release() -> Option<&'static Id> {
    // The marker is embedded in the running image for its whole lifetime.
    unsafe { embedded(coffee_watch_release()) }
}
pub(super) fn stamp(digest: &Id, release: &Id, generation: u32, slot: u8) -> bool {
    crate::retained::stage(digest, release, Some((generation, slot)))
}
pub(super) fn announce() {
    coffee_watch_announce()
}
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_usb_ota_poc_test_hold_if_requested() {
    // The sole caller is app_main during startup. The independent watchdog
    // sees only the atomic trial latch, never this boot record.
    static mut MEMORY: Authority = Authority::EMPTY;
    let memory = &raw mut MEMORY;
    let (recorded, hold) = trial::inspect(unsafe { &mut *memory });
    WATCH.trial(recorded, hold);
}
#[inline(never)]
pub(crate) fn trial_active() -> bool {
    WATCH.active()
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_ota_watchdog_trial_active() -> bool {
    trial_active()
}
#[cfg(any(feature = "update-host", target_arch = "xtensa"))]
pub(super) fn elapsed() -> u64 {
    WATCH.elapsed(clock())
}
