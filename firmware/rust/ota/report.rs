//! One diagnostic session across startup, mount and the selected recovery
//! path. Preserve the last phase on failure, even if NVS is unavailable.
#![forbid(unsafe_code)]
use super::report_adapter as io;
#[cfg(any(feature = "boot-host", target_arch = "xtensa"))]
use super::usb::nvs_adapter::Namespace;
use core::ffi::CStr;

const STACK_RESERVE: u32 = 2048;
pub(super) struct Report {
    #[cfg(any(feature = "boot-host", target_arch = "xtensa"))]
    handle: Option<Namespace<true>>,
    current: &'static CStr,
    warned: bool,
}
impl Report {
    pub(super) const fn new() -> Self {
        Self {
            #[cfg(any(feature = "boot-host", target_arch = "xtensa"))]
            handle: None,
            current: c"startup",
            warned: false,
        }
    }
    #[inline(never)]
    pub(super) fn phase(&mut self, phase: &'static CStr) {
        self.current = phase;
        #[cfg(any(feature = "boot-host", target_arch = "xtensa"))]
        self.save(c"");
        let remaining = io::trace(phase);
        if remaining < STACK_RESERVE && !self.warned {
            self.warned = true;
            io::warning(phase, STACK_RESERVE);
        }
    }
}

#[cfg(any(feature = "boot-host", target_arch = "xtensa"))]
impl Report {
    #[inline(never)]
    fn save(&mut self, message: &CStr) {
        let Some(store) = self.handle.as_mut() else {
            return;
        };
        // Failure to record diagnostics must not interrupt a recovery or
        // cause another flash operation. Commit only a complete record.
        let result = store
            .text(c"phase", self.current)
            .and_then(|_| store.text(c"error", message))
            .and_then(|_| store.unsigned(c"stack_free", io::stack_free()))
            .and_then(|_| store.signed(c"errno", io::errno()))
            .and_then(|_| store.flush());
        if let Err(code) = result {
            io::save_error(code);
        }
    }

    pub(super) fn finish(&mut self) {
        self.handle = None;
    }

    pub(super) fn startup(&mut self) {
        // Retained crash state must survive even a failed NVS startup.
        // Never erase existing NVS to recover the diagnostic namespace.
        io::prepare();
        self.handle = if io::nvs_flash_init() == 0 {
            Namespace::open(c"coffee_recovery").ok()
        } else {
            None
        };
        self.warned = false;
        self.current = c"startup";
        self.save(c"");
        self.current = c"usb-console-init";
    }
    pub(super) fn failure(&mut self, why: &CStr) {
        self.save(why);
        io::error(self.current, why);
    }
    #[inline(never)]
    pub(super) fn transaction(&mut self, code: i32, detail: Option<&'static CStr>) {
        let mut message = [0u8; 64];
        let mut digits = [b'0'; 10];
        let mut value = code as u32;
        for digit in digits.iter_mut().rev() {
            *digit += (value % 10) as u8;
            value /= 10;
        }
        let number = digits[..9]
            .iter()
            .skip_while(|d| **d == b'0')
            .chain(&digits[9..]);
        let suffix: &[u8] = if detail.is_some() { b"): " } else { b")" };
        let text = b"transaction step failed ("
            .iter()
            .chain(number)
            .chain(suffix)
            .chain(detail.unwrap_or(c"").to_bytes());
        // This is the persisted 64-byte, NUL-terminated recovery message.
        for (out, byte) in message[..63].iter_mut().zip(text) {
            *out = *byte;
        }
        self.failure(io::terminated(&mut message));
    }
}
