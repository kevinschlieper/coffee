//! A profile allocation can also contain the submitted descriptor.
//! The queue may wake storage and retire that allocation before the
//! producer returns. No Rust borrow crosses the send operation.
use super::Request;
use crate::{
    brew::profile::Program,
    snapshots::RecipeFields,
    storage::{
        request::{self, ProfileResult},
        sqlite_adapter::{ProfileWrite, RecipeEdit},
    },
};
use core::{mem::MaybeUninit, ptr::NonNull};

// The profile is at offset zero, so the worker can retire the entire
// allocation from the pointer in its own copied request.
#[repr(C)]
struct Write {
    profile: ProfileWrite,
    descriptor: Request,
}

unsafe extern "C" {
    safe fn coffee_query_available() -> bool;
    fn coffee_query_send(request: *const Request) -> bool;
    fn coffee_query_allocate(size: usize, external: bool) -> Option<NonNull<Write>>;
    fn coffee_slot_free(block: NonNull<u8>);
}

pub(in crate::storage) struct Pending(NonNull<Request>);

impl Pending {
    pub(in crate::storage) fn profile(
        fields: &RecipeFields,
        op: u8,
        kind: u32,
        program: &[u8],
        source: &[u8],
        external: bool,
    ) -> Option<Self> {
        let size = size_of::<Write>().checked_add(source.len())?;
        // SAFETY: the allocator returns exclusive, aligned, zeroed storage.
        // All fields are numeric, raw pointers or inactive union bytes.
        // Only the copied profile and trailing bytes survive admission.
        unsafe {
            let allocation = coffee_query_allocate(size, external)?;
            let bytes = allocation.cast::<u8>().as_ptr().add(size_of::<Write>());
            let write = &mut *allocation.as_ptr();
            write.profile.attach(kind, program, source, bytes);
            write.descriptor.kind = op;
            write.descriptor.recipe.fields = *fields;
            write.descriptor.recipe.profile = allocation.cast::<ProfileWrite>().as_ptr();
            Some(Self(NonNull::from(&mut write.descriptor)))
        }
    }

    pub(in crate::storage) fn program(&self) -> Option<&Program> {
        // Only profile() can install a non-null pointer. It is still
        // exclusively owned by this request, which has not been sent.
        let profile = unsafe { self.request().recipe.profile.as_ref() }?;
        profile.borrow().ok().map(|view| view.program)
    }

    pub(in crate::storage) fn request(&self) -> &Request {
        unsafe { self.0.as_ref() }
    }

    pub(in crate::storage) fn ready(&self) -> bool {
        coffee_query_available()
    }

    pub(in crate::storage) fn send(mut self, id: u32, time: u64) -> Result<(), Self> {
        let request = unsafe { self.0.as_mut() };
        request.job_id = id;
        request.submitted_at_us = time;
        // SAFETY: FreeRTOS consumes the complete descriptor by value.
        // On refusal the worker never received any pointer.
        if unsafe { coffee_query_send(self.0.as_ptr()) } {
            // The worker may already have freed the allocation.
            core::mem::forget(self);
            Ok(())
        } else {
            Err(self)
        }
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        // SAFETY: only unsent requests reach this point. It also covers
        // validation errors and an unavailable queue before job admission.
        unsafe { retire(self.0.as_ptr()) }
    }
}

// The worker owns a separate descriptor. On refusal the binding
// descriptor itself may be part of this allocation. Clear the pointer
// before releasing the block and never read the descriptor afterwards.
pub(super) unsafe fn retire(request: *mut Request) {
    let profile =
        unsafe { core::ptr::replace(&raw mut (*request).recipe.profile, core::ptr::null()) };
    if let Some(block) = NonNull::new(profile.cast_mut().cast()) {
        unsafe { coffee_slot_free(block) }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_data_plane_shot_submit(request: *mut Request) -> u32 {
    let Some(pointer) = NonNull::new(request) else {
        return 0;
    };
    // Ordinary descriptors are passed by value. Never adopt a pointer
    // supplied by the binding or a second queue producer.
    if !unsafe { (*request).recipe.profile.is_null() } {
        return 0;
    }
    Pending(pointer).submit()
}

// All spans are synchronous, immutable VM loans. Only the detached
// allocation above can reach the job queue. Empty buffers may be null.
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_recipe_profile_submit(
    input: &RecipeEdit,
    kind: u32,
    program: *const u8,
    size: usize,
    text: *const u8,
    length: usize,
    job: &mut MaybeUninit<u32>,
) -> ProfileResult {
    job.write(0);
    if size != 0 && (size != size_of::<Program>() || program.is_null()) {
        return ProfileResult::Length;
    }
    if length == 0 || length > crate::storage::recipes::MAX_TEXT || text.is_null() {
        return ProfileResult::Document;
    }
    let bytes = if size == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(program, size) }
    };
    let source = unsafe { core::slice::from_raw_parts(text, length) };
    match request::profile(&input.fields, kind, bytes, source) {
        Ok(id) => {
            job.write(id);
            ProfileResult::Queued
        }
        Err(error) => error,
    }
}
