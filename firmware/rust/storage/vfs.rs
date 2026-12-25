//! A database and its rollback journal share a single storage owner.
//! SQLite can call xOpen again while a main file is still live.
#![forbid(unsafe_code)]
use core::ffi::CStr;

pub(super) const CAPACITY: usize = 512;
const JOURNAL: &[u8] = b"-journal";

pub(super) struct Files {
    path: [u8; CAPACITY],
    length: usize,
}

pub(super) enum Rejection {
    Invalid(&'static CStr),
    Busy(&'static CStr),
}

impl Files {
    pub(super) const EMPTY: Self = Self {
        path: [0; CAPACITY],
        length: 0,
    };

    // SQLite lends a nonempty filename up to its first NUL. Keep a copy
    // of the exact accepted name, not a pointer into SQLite or a VM.
    pub(super) fn claim(&mut self, role: u8, path: &[u8]) -> Result<(), Rejection> {
        use Rejection::*;
        if path.is_empty() || path.len() >= CAPACITY {
            return Err(Invalid(c"invalid open path"));
        }
        match role {
            b'M' => {
                if self.length != 0 {
                    return Err(Busy(c"second database owner"));
                }
                for (out, byte) in self.path.iter_mut().zip(path) {
                    *out = *byte;
                }
                self.length = path.len();
            }
            b'J' => {
                if self.length == 0 || self.length + JOURNAL.len() >= CAPACITY {
                    return Err(Busy(c"journal without database owner"));
                }
                if path.len() != self.length + JOURNAL.len()
                    || !self.path.iter().take(self.length).chain(JOURNAL).eq(path)
                {
                    return Err(Busy(c"foreign journal path"));
                }
            }
            _ => return Err(Invalid(c"unsupported temporary file")),
        }
        Ok(())
    }

    pub(super) fn release(&mut self, role: u8) {
        if role == b'M' {
            self.length = 0;
        }
    }
}
