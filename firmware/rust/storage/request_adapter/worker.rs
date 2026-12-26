pub(in crate::storage) mod restore;
use super::{RECIPE_CREATE, RECIPE_REVISE, REVIEW_SAVE, Request};
use crate::{
    brew::profile::Program,
    snapshots::*,
    storage::{
        database::Handle,
        recipes::Profile,
        sqlite_adapter::{ProfileWrite, Store},
    },
};
use core::{ffi::CStr, mem::MaybeUninit, slice};

unsafe extern "C" {
    #[link_name = "coffee_brew_tick"]
    pub(in crate::storage) safe fn now() -> u64;
}

impl Request {
    pub(in crate::storage) fn edit<'a>(
        &'a self,
        fields: &mut RecipeFields,
    ) -> Result<Option<Profile<'a>>, i32> {
        if !matches!(self.kind, RECIPE_CREATE | RECIPE_REVISE) {
            return Err(21);
        }
        *fields = self.recipe.fields;
        let profile = unsafe { self.recipe.profile.as_ref() };
        profile.map(ProfileWrite::borrow).transpose()
    }
    pub(in crate::storage) fn review(&self) -> Option<&ShotReview> {
        if self.kind != REVIEW_SAVE {
            return None;
        }
        Some(unsafe { &self.payload.review })
    }
}

// These are the only typed views of the query arena. A new mutable
// borrow resets the selected member, ending any previous view. All
// members contain plain numbers and arrays with valid all-zero values.
#[repr(C)]
#[derive(Clone, Copy)]
struct Selection {
    recipe: MaybeUninit<Recipe>,
    program: Program,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Edit {
    recipe: MaybeUninit<Recipe>,
    fields: RecipeFields,
}

macro_rules! scratch {
    ($($name:ident:$ty:ty),*)=>{
        #[repr(C)]
        pub(in crate::storage) union Slot {
            edit:Edit, selection:Selection,
            $($name:$ty),*
        }
        pub(in crate::storage) struct Scratch<'a>(&'a mut MaybeUninit<Slot>);
        impl Scratch<'_>{
            $(pub(in crate::storage) fn $name(&mut self)-> &mut $ty {
                unsafe {
                    let p=self.0.as_mut_ptr().cast::<$ty>();
                    p.write_bytes(0,1);
                    &mut *p
                }
            })*
        }
    };
}
scratch!(
    recipes:RecipePage,
    detail:ShotRecord,
    shots:ShotPage,
    statistics:StatisticsPage,
    samples:SamplePage,
    scale:ScalePage,
    pressure:PressurePage,
    debug:DebugPage,
    stop:StopLearning,
    temperature:TemperatureLearning,
    review:MaybeUninit<ShotReview>
);
const _: () = {
    assert!(size_of::<Slot>() <= crate::storage::fit::QUERY_BYTES);
    assert!(align_of::<Slot>() <= align_of::<u64>());
};
impl Scratch<'_> {
    pub(in crate::storage) fn selection(&mut self) -> (&mut MaybeUninit<Recipe>, &mut Program) {
        unsafe {
            let p = self.0.as_mut_ptr().cast::<Selection>();
            p.write_bytes(0, 1);
            (&mut (*p).recipe, &mut (*p).program)
        }
    }
    pub(in crate::storage) fn edit(&mut self) -> (&mut MaybeUninit<Recipe>, &mut RecipeFields) {
        unsafe {
            let p = self.0.as_mut_ptr().cast::<Edit>();
            p.write_bytes(0, 1);
            (&mut (*p).recipe, &mut (*p).fields)
        }
    }
}

// Private to the storage owner. Only initialized thermal records can
// reach the response writer. Never expose a mutable uninitialized slice
// to the application or let the driver exceed the supplied page size.
impl Store {
    pub(in crate::storage) fn recording_thermal(
        &mut self,
        w: crate::storage::history::Window<'_>,
        history: bool,
        page: &mut SamplePage,
    ) -> Result<(), i32> {
        (page.thermal_count, page.thermal_eof) =
            self.thermal_page(w, 0, history, &mut page.thermal_samples, |row| row)?;
        Ok(())
    }
}

pub(in crate::storage) type Json = [MaybeUninit<u8>; SHOT_JOB_RESULT_MAX];
type Buffers<'a> = (&'a mut MaybeUninit<Slot>, &'a mut Json);

pub(in crate::storage) struct Query<'a> {
    store: Store,
    buffers: Option<Buffers<'a>>,
}

impl Query<'_> {
    #[inline(always)]
    pub(in crate::storage) fn execute(
        &mut self,
        request: &Request,
        reply: &mut JobDelivery,
    ) -> Result<Option<&[u8]>, (i32, bool)> {
        let Some((slot, output)) = self.buffers.take() else {
            return Err((-1, false));
        };
        let store = &mut self.store;
        if !store.available() {
            return Err((-1, false));
        }
        if store.fit_slot().is_some() {
            return Err((5, false)); // SQLITE_BUSY
        }
        // Touch the reusable slot only after excluding an active fit.
        let mut scratch = Scratch(slot);
        request
            .run(store, &mut scratch, output, reply)
            .map_err(|code| (code, !store.available()))?;
        let len = reply.length as usize;
        if !crate::jobs::Jobs::accepts(len, output.len()) {
            return Ok(None);
        }
        // SAFETY: the encoder reports only initialized bytes on success.
        // Its borrow of the output has ended. The returned prefix keeps
        // this query borrowed until delivery releases the source.
        Ok(Some(unsafe {
            slice::from_raw_parts(output.as_ptr().cast(), len)
        }))
    }
    pub(in crate::storage) fn detail(&self) -> Option<&CStr> {
        self.store.diagnostic()
    }
    pub(in crate::storage) fn degraded(&self, message: &CStr) {
        crate::storage::health::database(Some(self.detail().unwrap_or(message)))
    }
}

// One loan spans execution, publication and retirement. An unavailable
// buffer still completes the job and retires its detached profile.
#[inline(never)]
pub(in crate::storage) fn query(
    owner: Handle,
    request: &mut Request,
    buffers: Option<Buffers<'_>>,
    retry: &mut u64,
) -> i32 {
    let result = request.process(
        Query {
            store: Store::attach(owner),
            buffers,
        },
        retry,
    );
    // SAFETY: this is the queue's private copy. The last borrow of
    // the profile, including the source text, ended with process().
    unsafe { super::queue::retire(request) };
    result
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_db_query(
    owner: Handle,
    request: &mut Request,
    slot: *mut MaybeUninit<Slot>,
    json: *mut Json,
    retry: &mut u64,
) -> i32 {
    let buffers = if slot.is_null() || !slot.is_aligned() || json.is_null() {
        None
    } else {
        Some(unsafe { (&mut *slot, &mut *json) })
    };
    query(owner, request, buffers, retry)
}
