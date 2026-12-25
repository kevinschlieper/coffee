//! Fixed-size identities shared by workspace and control admission.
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

pub(crate) enum Identity {
    Token,
    Revision,
    Update,
}

impl Identity {
    pub(crate) fn accepts(self, value: &[u8]) -> bool {
        match self {
            Self::Token => !value.is_empty() && value.iter().all(u8::is_ascii_graphic),
            Self::Revision => value.len() == 64 && value.iter().all(u8::is_ascii_hexdigit),
            Self::Update => value.len() == 64 && value.iter().copied().all(lower_hex),
        }
    }
}
