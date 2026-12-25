//! One successful task launch makes both RTOS handles permanent.
//! Copy the pair under the mailbox lock before entering any driver.
use super::{Command, Handoff, locked};
use core::{ffi::c_void, mem, ptr::NonNull};

type Handle = NonNull<c_void>;
unsafe extern "C" {
    fn coffee_brew_create_mutex() -> Option<Handle>;
    fn coffee_brew_delete_mutex(mutex: Handle);
    fn coffee_brew_spawn(events: NonNull<u8>) -> Option<Handle>;
    fn coffee_brew_try_lock(mutex: Handle, timeout: u32) -> bool;
    fn coffee_brew_unlock(mutex: Handle);
    fn coffee_brew_stack_free(task: Handle) -> u32;
}

pub(in crate::brew::runtime) struct Reservation(Handle);

impl Reservation {
    pub(in crate::brew::runtime) fn create() -> Option<Self> {
        // SAFETY: the boot claim serializes creation and rollback.
        unsafe { coffee_brew_create_mutex() }.map(Self)
    }

    pub(in crate::brew::runtime) fn launch(self, events: Handoff) -> Result<Worker, Handoff> {
        // SAFETY: no reference to the allocation exists. FreeRTOS can
        // run the task before this call returns. Only a failed creation
        // can return the batch or destroy the unpublished mutex.
        let Some(task) = (unsafe { coffee_brew_spawn(events.0) }) else {
            return Err(events);
        };
        let worker = Worker {
            task,
            mutex: self.0,
        };
        mem::forget(events);
        mem::forget(self);
        Ok(worker)
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        unsafe { coffee_brew_delete_mutex(self.0) }
    }
}

#[derive(Clone, Copy)]
pub(in crate::brew::runtime) struct Worker {
    task: Handle,
    mutex: Handle,
}

impl Worker {
    #[cfg(feature = "brew-host")]
    pub(in crate::brew::runtime) unsafe fn fixture(task: Handle, mutex: Handle) -> Self {
        Self { task, mutex }
    }

    pub(in crate::brew::runtime) fn acquire(self, timeout: u32) -> Option<Producer> {
        // SAFETY: every published worker has a live mutex through reboot.
        if unsafe { coffee_brew_try_lock(self.mutex, timeout) } {
            Some(Producer(self.mutex))
        } else {
            None
        }
    }
}

pub(in crate::brew::runtime) struct Producer(Handle);

impl Producer {
    pub(in crate::brew::runtime) fn submit(&self, input: &Command) -> u32 {
        super::submit(input)
    }
}

impl Drop for Producer {
    fn drop(&mut self) {
        // SAFETY: only a successful acquire constructs this guard.
        unsafe { coffee_brew_unlock(self.0) }
    }
}

#[unsafe(no_mangle)]
extern "C" fn coffee_brew_runtime_stack_min_free_bytes() -> u32 {
    locked(|state| state.worker).map_or(0, |worker| unsafe { coffee_brew_stack_free(worker.task) })
}
