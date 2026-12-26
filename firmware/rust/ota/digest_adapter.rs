//! Recovery lends preallocated contexts. The storage writer owns its
//! context across turns. The pinned SDK stores its state by value and
//! no driver retains the context address or input slices between calls.
use core::{borrow::BorrowMut, mem::MaybeUninit};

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
    #[cfg(any(
        target_arch = "xtensa",
        feature = "image-host",
        feature = "recovery-host"
    ))]
    pub(super) fn start(&mut self) -> Option<Digest<&mut Self>> {
        Digest::initialized(self)
    }
}
pub(super) struct Digest<T: BorrowMut<Context>>(T);
#[cfg(any(feature = "update-host", target_arch = "xtensa"))]
impl Digest<Context> {
    pub(super) fn begin() -> Option<Self> {
        Self::initialized(Context::new())
    }
}
impl<T: BorrowMut<Context>> Digest<T> {
    // Only the two constructors above can create a digest. Both guarantee
    // that every borrow returns the very same initialized SDK state.
    fn initialized(mut context: T) -> Option<Self> {
        // Even a failed start initializes the SDK context. then_some
        // drops the guard on failure so it is freed exactly once.
        let ok = unsafe { coffee_image_hash_start(context.borrow_mut()) };
        ok.then_some(Self(context))
    }
    pub(super) fn update(&mut self, data: &[u8]) -> bool {
        unsafe { coffee_image_hash_update(self.0.borrow_mut(), data.as_ptr(), data.len()) }
    }
    pub(super) fn finish(mut self) -> Option<[u8; 32]> {
        let mut digest = [0; 32];
        unsafe { coffee_image_hash_end(self.0.borrow_mut(), &mut digest) }.then_some(digest)
    }
}
impl<T: BorrowMut<Context>> Drop for Digest<T> {
    fn drop(&mut self) {
        unsafe { coffee_image_hash_free(self.0.borrow_mut()) }
    }
}
