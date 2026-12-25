//! SNTP is serialized by the workspace. Its independent TCP/IP callback
//! only marks the clock valid and wakes the display.
use core::ffi::{CStr, c_char};

unsafe extern "C" {
    fn coffee_sntp_open(server: *const c_char) -> i32;
    #[link_name = "coffee_sntp_interval"]
    pub(super) safe fn interval(milliseconds: u32) -> i32;
    #[link_name = "esp_netif_sntp_start"]
    pub(super) safe fn start() -> i32;
    #[link_name = "esp_netif_sntp_deinit"]
    pub(super) safe fn close();
}

pub(super) fn open(server: &'static CStr) -> i32 {
    // SAFETY: ESP-IDF retains this address until deinitialization.
    unsafe { coffee_sntp_open(server.as_ptr()) }
}

#[unsafe(no_mangle)]
extern "C" fn coffee_clock_sync_set_connected(online: bool) -> i32 {
    crate::clock::set_connected(online)
}

#[unsafe(no_mangle)]
extern "C" fn coffee_clock_synchronized() {
    crate::clock::synchronized();
}

#[unsafe(no_mangle)]
extern "C" fn coffee_clock_sync_status() -> u8 {
    crate::clock::status()
}
