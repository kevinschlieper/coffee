//! Detached link status and retry timing shared with the pump owner.
#![forbid(unsafe_code)]
#[cfg(any(
    target_arch = "xtensa",
    feature = "dimmer-host",
    feature = "pump-api-host"
))]
use crate::snapshots::Link;
pub(super) const I2C: u8 = 1;
pub(super) const UART: u8 = 2;
pub(super) const SET_NO_ACK: &[u8] = b"set_no_ack";

pub(super) fn copy(dst: &mut [u8], src: &[u8]) {
    for (out, byte) in dst.iter_mut().zip(src.iter().chain(core::iter::once(&0))) {
        *out = *byte;
        if *byte == 0 {
            break;
        }
    }
    if let Some(last) = dst.last_mut() {
        *last = 0;
    }
}

#[cfg(any(
    target_arch = "xtensa",
    feature = "dimmer-host",
    feature = "pump-api-host"
))]
impl Link {
    pub(super) fn error(&mut self, message: &[u8]) {
        copy(&mut self.interface_error, message);
    }

    pub(super) fn diagnostics_clear(&mut self) {
        self.i2c_version_transfer_result_valid = 0;
        self.i2c_version_transfer_result = 0;
        self.i2c_address_probe_result_valid = 0;
        self.i2c_address_probe_result = 0;
        self.i2c_status_discarded_valid = 0;
        self.i2c_status_discarded = 0;
        self.i2c_status_authoritative_valid = 0;
        self.i2c_status_authoritative = 0;
        self.i2c_status_rejected_valid = 0;
        self.i2c_status_rejected = 0;
    }

    pub(super) fn clear_runtime(&mut self) {
        self.dimmer_status_valid = 0;
        self.dimmer_error_valid = 0;
        self.dimmer_calibration_valid = 0;
        self.dimmer_calibration_ready = 0;
        self.dimmer_level_valid = 0;
    }

    pub(super) fn clear(&mut self, version: bool) {
        self.diagnostics_clear();
        self.clear_runtime();
        if version {
            self.dimmer_version_valid = 0;
        }
    }
}

#[cfg(any(target_arch = "xtensa", feature = "pump-api-host"))]
pub(in crate::pump) fn pending(link: &mut Link) {
    link.clear(link.interface_mode != I2C);
    link.error(b"");
    link.interface_transition_pending = 1;
}

#[cfg(any(
    test,
    target_arch = "xtensa",
    feature = "dimmer-host",
    feature = "machine-host"
))]
#[derive(Default)]
pub(super) struct Retry {
    failures: u8,
    pub(super) next: u64,
}

#[cfg(any(
    test,
    target_arch = "xtensa",
    feature = "dimmer-host",
    feature = "machine-host"
))]
impl Retry {
    pub(super) fn failed(&mut self, now: u64) {
        self.failures = self.failures.saturating_add(1);
        let shift = self.failures - 1;
        let delay = if shift > 50 {
            u64::MAX
        } else {
            10_000u64 << shift
        };
        self.next = now.saturating_add(delay);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lost_acks_back_off_without_wrapping_the_clock() {
        let mut retry = Retry::default();
        for delay in [10_000, 20_000, 40_000, 80_000, 160_000, 320_000, 640_000] {
            let at = retry.next;
            retry.failed(at);
            assert_eq!(retry.next - at, delay);
        }
        retry.failed(u64::MAX - 1);
        assert_eq!(retry.next, u64::MAX);
        for _ in 0..300 {
            retry.failed(1);
        }
        assert_eq!(retry.next, u64::MAX);
    }
}
