//! Both boot images lend the SDK an aligned context. Moving a 120-byte
//! context through nested streaming calls would create several large
//! stack temporaries, so ownership changes never move the SDK storage.
use core::mem::MaybeUninit;

unsafe extern "C" {
    fn coffee_image_hash_start(ctx: &mut Context) -> bool;
    fn coffee_image_hash_update(ctx: &mut Context, bytes: *const u8, len: usize) -> bool;
    fn coffee_image_hash_end(ctx: &mut Context, digest: &mut [u8; 32]) -> bool;
    fn coffee_image_hash_free(ctx: &mut Context);
}

#[repr(C, align(8))]
pub(super) struct Context([MaybeUninit<u8>; 120]);
impl Context {
    pub(super) const fn new() -> Self {
        Self([MaybeUninit::uninit(); 120])
    }
    pub(super) fn start(&mut self) -> Option<Digest<'_>> {
        // Even a failed start requires exactly one free.
        let ok = unsafe { coffee_image_hash_start(self) };
        ok.then_some(Digest(self))
    }

    fn update(&mut self, data: &[u8]) -> bool {
        unsafe { coffee_image_hash_update(self, data.as_ptr(), data.len()) }
    }
}

pub(super) struct Digest<'a>(&'a mut Context);
impl Digest<'_> {
    pub(super) fn update(&mut self, data: &[u8]) -> bool {
        self.0.update(data)
    }

    pub(super) fn finish(self) -> Option<[u8; 32]> {
        let mut digest = [0; 32];
        unsafe { coffee_image_hash_end(self.0, &mut digest) }.then_some(digest)
    }
}
impl Drop for Digest<'_> {
    fn drop(&mut self) {
        unsafe { coffee_image_hash_free(self.0) }
    }
}

// One storage worker can hold an unfinished digest between queue turns.
// All other operations use a temporary loan with the same cleanup rules.
#[cfg(any(feature = "update-host", target_arch = "xtensa"))]
pub(super) struct Hash {
    context: Context,
    live: bool,
}
#[cfg(any(feature = "update-host", target_arch = "xtensa"))]
impl Hash {
    pub(super) const EMPTY: Self = Self {
        context: Context::new(),
        live: false,
    };

    pub(super) fn temporary(&mut self) -> Option<Digest<'_>> {
        if self.live {
            return None;
        }
        self.context.start()
    }
    pub(super) fn begin(&mut self) -> Option<()> {
        // Transfer cleanup to this worker until finish, abort or replacement.
        let digest = self.temporary()?;
        core::mem::forget(digest);
        self.live = true;
        Some(())
    }
    pub(super) fn update(&mut self, bytes: &[u8]) -> bool {
        self.live && self.context.update(bytes)
    }
    fn take(&mut self) -> Option<Digest<'_>> {
        if core::mem::take(&mut self.live) {
            Some(Digest(&mut self.context))
        } else {
            None
        }
    }
    pub(super) fn finish(&mut self) -> Option<[u8; 32]> {
        self.take()?.finish()
    }
    pub(super) fn cancel(&mut self) {
        drop(self.take());
    }
}
#[cfg(any(feature = "update-host", target_arch = "xtensa"))]
impl Drop for Hash {
    fn drop(&mut self) {
        self.cancel();
    }
}
