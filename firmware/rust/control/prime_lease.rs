//! The calibration pulse and safe-off request belong to one UART
//! generation. Preemption, late releases and failed locks cannot grant
//! authority over a later pulse.
#![forbid(unsafe_code)]
use super::{OK, request_adapter as port, signal_adapter as signal};

fn running() -> bool {
    crate::client_adapter::workspace::with_run(|client, run| client.running(port::lifecycle(), run))
}

pub(crate) fn claim(timeout: u32, generation: &mut u32) -> bool {
    *generation = 0;
    if !running() || !signal::reserve(1) {
        return false;
    }
    let mut admitted = false;
    if signal::settle(1) && port::transmit(1, true) {
        admitted = signal::locked(true, |core| {
            // A stop or manual request can win while we drain commands.
            if !running() || core.prime_claim(signal::now(), timeout) != OK {
                return false;
            }
            *generation = core.startup_prime.generation;
            true
        })
        .unwrap_or(false);
        port::transmit(1, false);
    }
    signal::finish(1) && admitted
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) fn start(generation: u32, on_us: u32) -> bool {
    generation != 0
        && running()
        && signal::locked(true, |core| {
            running() && core.prime_start(generation, signal::now(), on_us) == OK
        }) == Some(true)
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) fn current(generation: u32) -> bool {
    generation != 0
        && signal::locked(false, |core| core.prime_current(generation, signal::now())) == Some(true)
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) fn release(generation: u32) -> bool {
    generation != 0
        && signal::transaction(|core, _| {
            let owned = core.startup_prime.generation == generation && core.startup_prime.held();
            if owned {
                core.release_prime(generation, true);
            }
            (owned, owned)
        })
        .unwrap_or(false)
}
