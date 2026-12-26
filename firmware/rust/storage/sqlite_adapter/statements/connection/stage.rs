//! PSRAM is a zeroed, aligned Stage allocation. Applying an event pins
//! this allocation until the last receipt, even across a fatal VFS error.
#[cfg(not(target_arch = "xtensa"))]
use super::Handle;
use super::{DB, MISUSE, Store};
#[cfg(not(target_arch = "xtensa"))]
use crate::snapshots::{ShotEvent, ShotLoss};
use crate::storage::admission::{Input, Stage};

impl Store {
    pub(in crate::storage) fn error_scope<T>(&mut self, call: impl FnOnce(&mut Self) -> T) -> T {
        use crate::storage::sqlite_adapter::vfs;
        vfs::begin();
        let value = call(self);
        vfs::end();
        value
    }
}

impl Store {
    #[cfg(any(target_arch = "xtensa", feature = "delivery-host"))]
    #[inline(always)]
    pub(in crate::storage) fn apply(&mut self, input: Input<'_>) -> i32 {
        apply(self, input)
    }
}

// Capture the caller's task here, just like the real storage worker.
// A test client supplies only the owner and the borrowed input.
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_shot_store_apply_event(owner: Handle, event: Option<&ShotEvent>) -> i32 {
    let (Some(mut db), Some(event)) = (Store::client(owner), event) else {
        return MISUSE;
    };
    apply(&mut db, Input::Event(event))
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_shot_store_apply_loss(owner: Handle, loss: Option<&ShotLoss>) -> i32 {
    let (Some(mut db), Some(loss)) = (Store::client(owner), loss) else {
        return MISUSE;
    };
    apply(&mut db, Input::Loss(loss))
}

#[inline(never)]
fn apply(store: &mut Store, input: Input<'_>) -> i32 {
    let (task, owner) = (store.task, store.owner);
    let Some(loan) = DB.access(task, owner, |s| {
        if s.busy() {
            return Err(5);
        }
        let Some(stage) = s.available_stage() else {
            return Ok(None);
        };
        if !s.admit() {
            return Err(5);
        }
        Ok(Some(stage.cast::<Stage>()))
    }) else {
        return MISUSE;
    };
    match loan {
        Err(code) => code,
        Ok(None) => store.run_admission(None, input),
        Ok(Some(mut stage)) => {
            // SAFETY: the session marks this loan active before returning
            // the pointer. Neither close nor a nested caller can obtain it.
            let rc = store.run_admission(Some(unsafe { stage.as_mut() }), input);
            super::super::cleanup(task, owner, true);
            rc
        }
    }
}

impl Store {
    pub(in crate::storage) fn pending_shot(&self, id: &[u8]) -> Option<bool> {
        DB.access(self.task, self.owner, |s| {
            // SAFETY: no mutable Stage loan exists and the session is borrowed.
            s.available_stage()
                .map(|stage| unsafe { stage.cast::<Stage>().as_ref() }.pending(id))
        })
        .flatten()
    }
}
