//! A database and its rollback journal share a single storage owner.
//! SQLite can call xOpen again while a main file is still live.
#![forbid(unsafe_code)]
use core::ffi::CStr;

pub(super) const CAPACITY: usize = 512;
const JOURNAL: &[u8] = b"-journal";

pub(super) struct Files {
    pub(super) error: Diagnostic,
    path: [u8; CAPACITY],
    length: usize,
}

pub(super) enum Rejection {
    Invalid(&'static CStr),
    Busy(&'static CStr),
}

impl Files {
    pub(super) const EMPTY: Self = Self {
        error: Diagnostic::EMPTY,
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

// The first error of a shot commit must survive rollback, statement
// cleanup and file close. Outside a scope the most recent error wins.
pub(super) struct Diagnostic {
    text: [u8; 128],
    used: usize,
    scoped: bool,
}

pub(super) struct Io {
    pub(super) descriptor: i32,
    pub(super) role: u8,
    pub(super) offset: i64,
    pub(super) amount: i32,
}

impl Diagnostic {
    const EMPTY: Self = Self {
        text: [0; 128],
        used: 0,
        scoped: false,
    };

    pub(super) fn begin(&mut self) {
        self.used = 0;
        self.scoped = true;
    }

    pub(super) fn end(&mut self) {
        self.scoped = false;
    }

    #[inline(never)]
    fn append(&mut self, bytes: &[u8]) {
        let limit = self.text.len() - 1;
        for (out, byte) in self.text.iter_mut().take(limit).skip(self.used).zip(bytes) {
            *out = *byte;
            self.used += 1;
        }
    }

    #[inline(never)]
    fn signed(&mut self, value: i64) {
        if value < 0 {
            self.append(b"-");
        }
        self.append(super::digits(&mut [0; 20], value.unsigned_abs()));
    }

    pub(super) fn record(&mut self, operation: &CStr, code: i32, io: Option<Io>) {
        if self.scoped && self.used != 0 {
            return;
        }
        self.used = 0;
        self.append(operation.to_bytes());
        if let Some(io) = io {
            self.append(b" fd");
            self.signed(io.descriptor.into());
            self.append(&[b' ', b'r', io.role]);
            if io.amount >= 0 {
                self.append(b" off");
                self.signed(io.offset);
                self.append(b" n");
                self.signed(io.amount.into());
            }
            self.append(b" e");
        } else {
            self.append(b": errno ");
        }
        self.signed(code.into());
    }

    pub(super) fn bytes(&self) -> &[u8] {
        self.text.get(..self.used).unwrap_or_default()
    }
}
