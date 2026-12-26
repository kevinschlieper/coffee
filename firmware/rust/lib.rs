//! Allocation-free control code shared by the CoreS3 image and host witnesses.
//!
//! The native headers in firmware/native_transport define the C boundary.
//! As in those interfaces, input pointers must denote initialized values,
//! outputs must be writable and exclusive, and buffers must cover the given
//! lengths. Borrowed pointers expire on return. Transferred native resources
//! belong to their Rust owner until they are explicitly retired.
#![cfg_attr(not(test), no_std)]
#![deny(unsafe_op_in_unsafe_fn)]

// The board and the production host witnesses use the same fixed-size
// command and snapshot declarations. No mutable owner state crosses here.
#[allow(dead_code)]
mod snapshots {
    include!(concat!(env!("OUT_DIR"), "/snapshots.rs"));
    mod event_adapter;
    pub(crate) use event_adapter::ShotPayload;

    // Keep a trailing NUL even when an input exceeds its field width.
    pub(crate) fn copy_text<const N: usize>(out: &mut [u8; N], value: &[u8]) {
        out.fill(0);
        for (dst, src) in out.iter_mut().take(N - 1).zip(value) {
            *dst = *src;
        }
    }

    pub(crate) fn digest_hex(digest: &[u8; 32]) -> [u8; 65] {
        let digits = b"0123456789abcdef";
        let mut out = [0; 65];
        for (i, &byte) in digest.iter().enumerate() {
            out[i * 2] = digits[usize::from(byte >> 4)];
            out[i * 2 + 1] = digits[usize::from(byte & 15)];
        }
        out
    }
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
mod boot;
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
mod boot_adapter;
#[cfg(any(
    target_arch = "xtensa",
    feature = "history-host",
    feature = "pump-host"
))]
mod capture_preference_adapter;
mod client;
#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
mod client_adapter;
#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
mod clock;
#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
mod clock_adapter;
mod control;
#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
mod cpu;
#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
mod cpu_adapter;
mod id_adapter;
mod job_adapter;
mod jobs;
mod release;
mod release_adapter;
#[cfg(any(
    target_arch = "xtensa",
    feature = "watch-host",
    feature = "update-host",
    feature = "startup-host"
))]
mod retained;
#[cfg(any(
    target_arch = "xtensa",
    feature = "watch-host",
    feature = "update-host",
    feature = "startup-host"
))]
mod retained_adapter;
#[cfg(any(target_arch = "xtensa", feature = "startup-host"))]
mod startup;
#[cfg(all(
    feature = "screen-host",
    not(any(target_arch = "xtensa", feature = "startup-host"))
))]
#[path = "startup_observer.rs"]
mod startup;
#[cfg(any(target_arch = "xtensa", feature = "startup-host"))]
mod startup_adapter;
#[cfg(any(target_arch = "xtensa", feature = "requests-host"))]
mod vm;
#[cfg(any(target_arch = "xtensa", feature = "requests-host"))]
mod vm_adapter;

#[cfg(not(test))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    unsafe extern "C" {
        fn abort() -> !;
    }
    // A panic must never unwind into the FreeRTOS owner.
    unsafe { abort() }
}

type Context = *mut core::ffi::c_void;

// Keep each synchronous C callback at a named, typed boundary. The stack
// verifier can identify the function pointer in the first ABI register.
macro_rules! callback {
    ($name:ident, $ty:ident, ($($arg:ident: $arg_type:ty),*) -> $ret:ty) => {
        type $ty = extern "C" fn(Context, $($arg_type),*) -> $ret;
        #[inline(never)]
        extern "C" fn $name(f: $ty, ctx: Context, $($arg: $arg_type),*) -> $ret {
            f(ctx, $($arg),*)
        }
    };
}

mod brew;
mod display;
mod identity;
mod identity_adapter;
mod inbox;
mod inbox_adapter;
mod ingress;
#[cfg(not(target_arch = "xtensa"))]
mod ingress_adapter;
mod machine_adapter;
mod math;
mod meter;
mod ota;
mod pressure;
mod pressure_adapter;
mod pump;
mod scale;
mod storage;
mod temperature;
mod thermal;
mod thermal_adapter;
#[cfg(any(target_arch = "xtensa", feature = "wake-host"))]
mod wake;
mod wake_adapter;

fn median3(a: i32, b: i32, c: i32) -> i32 {
    a.min(b).max(a.max(b).min(c))
}

mod recorder;
mod transport;
mod usb;
mod usb_adapter;
