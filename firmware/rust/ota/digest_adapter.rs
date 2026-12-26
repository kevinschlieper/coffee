//! Every digest borrows one aligned SDK context through cleanup, including
//! a failed start. Nothing retains an input slice or a pointer to the digest.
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
    pub(super) fn start(&mut self) -> Option<Hash<'_>> {
        let ok = unsafe { coffee_image_hash_start(self) };
        ok.then_some(Hash(self))
    }
}
pub(super) struct Hash<'a>(&'a mut Context);
impl Hash<'_> {
    pub(super) fn update(&mut self, data: &[u8]) -> bool {
        unsafe { coffee_image_hash_update(self.0, data.as_ptr(), data.len()) }
    }
    pub(super) fn finish(self) -> Option<[u8; 32]> {
        let mut digest = [0; 32];
        unsafe { coffee_image_hash_end(self.0, &mut digest) }.then_some(digest)
    }
}
impl Drop for Hash<'_> {
    fn drop(&mut self) {
        unsafe { coffee_image_hash_free(self.0) }
    }
}
