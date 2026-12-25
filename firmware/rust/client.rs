//! Bounded client fields shared by workspace and native admission.
#![forbid(unsafe_code)]
#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
pub(crate) mod workspace;

pub(super) type Id = [u8; 65];
pub(crate) type Session = [u8; 64];

pub(crate) fn session_id(session: &Session) -> Option<&[u8]> {
    let end = session.iter().position(|&b| b == 0)?;
    let id = &session[..end];
    (!id.is_empty()
        && id
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':')))
    .then_some(id)
}

// A profile revision accepts both hex cases. The update API requires a
// canonical lowercase spelling even for the more permissive USB format.
pub(crate) fn lower_hex(byte: u8) -> bool {
    byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
}

pub(crate) enum Text {
    Token,
    Revision,
    Update,
    Capture,
    Shot,
    Notes,
}

impl Text {
    pub(crate) fn accepts(self, value: &[u8]) -> bool {
        match self {
            Self::Token => !value.is_empty() && value.iter().all(u8::is_ascii_graphic),
            Self::Revision => value.len() == 64 && value.iter().all(u8::is_ascii_hexdigit),
            Self::Update => value.len() == 64 && value.iter().copied().all(lower_hex),
            Self::Capture => value.len() == 32 && value.iter().copied().all(lower_hex),
            Self::Shot => !value.is_empty() && !value.iter().any(u8::is_ascii_control),
            // Avoid pulling libcore's out-of-line memchr (and host unwind
            // support) into the same no_std archive as the VM binding.
            Self::Notes => value.iter().all(|&b| b != 0),
        }
    }
}

pub(crate) enum TimestampError {
    Range,
    Digits,
}

// The workspace sends decimal text so a 32-bit VM need not represent a
// SQLite timestamp. Leading zeroes count toward the wire limit.
pub(crate) fn timestamp(text: &[u8]) -> Result<i64, TimestampError> {
    use TimestampError::*;
    if !(1..=19).contains(&text.len()) {
        return Err(Range);
    }
    let mut value = 0i64;
    for &byte in text {
        if !byte.is_ascii_digit() {
            return Err(Digits);
        }
        value = value
            .checked_mul(10)
            .and_then(|v| v.checked_add(i64::from(byte - b'0')))
            .ok_or(Range)?;
    }
    Ok(value)
}
