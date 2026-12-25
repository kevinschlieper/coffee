//! One successful launch owns the queue backing arrays until reboot.
//! A retry may reuse the deadline timer but can never inherit a queue.
#![forbid(unsafe_code)]
use super::{lifecycle_adapter::manager, start_adapter as port};
use port::{Ports, Timer};

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(super) struct Heap {
    pub(super) free: u32,
    pub(super) largest: u32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(super) struct Controller {
    before: Heap,
    after: Heap,
    result: i32,
    attempted: bool,
    complete: bool,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(super) struct Memory {
    pub(super) internal: Heap,
    pub(super) external: Heap,
    pub(super) nimble: Controller,
}

impl Memory {
    pub(super) const EMPTY: Self = {
        let heap = Heap {
            free: 0,
            largest: 0,
        };
        Self {
            internal: heap,
            external: heap,
            nimble: Controller {
                before: heap,
                after: heap,
                result: 0,
                attempted: false,
                complete: false,
            },
        }
    };
}

pub(super) struct Startup {
    queues: Option<Ports>,
    timer: Option<Timer>,
}

impl Startup {
    pub(super) const EMPTY: Self = Self {
        queues: None,
        timer: None,
    };

    pub(super) fn launch(&mut self, no_memory: i32) {
        if self.queues.is_some() {
            return;
        }
        let memory = port::memory();
        let now = port::now();
        let Some(peer) = port::request(now, memory) else {
            return;
        };
        if let Err(error) = self.try_launch(now, peer, no_memory) {
            // The attempt has dropped both queues and their storage before
            // restoring admission. VM replacement can now retry safely.
            let failed = port::now();
            manager(|owner| owner.start_error(error, failed));
        }
    }

    fn try_launch(
        &mut self,
        now: u64,
        peer: Option<super::lifecycle::discovery::Peer>,
        no_memory: i32,
    ) -> Result<(), i32> {
        // Both ports must be usable before the manager can run. No
        // lifecycle lock spans allocation, recording or task creation.
        let ports = Ports::open().ok_or(no_memory)?;
        if let Some(peer) = peer {
            super::client::selection(now, peer, 0);
        }
        self.arm_and_start(no_memory)?;
        self.queues = Some(ports);
        Ok(())
    }

    fn arm_and_start(&mut self, no_memory: i32) -> Result<(), i32> {
        let timer = match &self.timer {
            Some(timer) => timer,
            None => self.timer.insert(Timer::create(no_memory)?),
        };
        let now = port::now();
        let remaining = manager(|owner| owner.remaining(now));
        let result = timer
            .arm(remaining)
            .and_then(|()| port::launch_manager(no_memory));
        if result.is_err() {
            timer.stop();
        }
        result
    }
}

pub(super) fn timeout(error: i32) {
    let now = port::now();
    if manager(|owner| owner.expire(now, error)) {
        port::signal();
    }
}

// The S3 controller can assert in ROM before returning an allocation
// error. Check both the total DMA heap and its largest contiguous block.
#[inline(never)]
pub(super) fn controller(no_memory: i32, initialize: impl FnOnce() -> i32) -> i32 {
    let mut sample = Controller {
        before: port::dma(),
        ..Controller::default()
    };
    if sample.before.free < 40 * 1024 || sample.before.largest < 16 * 1024 {
        sample.result = no_memory;
    } else {
        sample.attempted = true;
        port::publish(sample);
        sample.result = initialize();
        sample.after = port::dma();
    }
    sample.complete = true;
    port::publish(sample);
    sample.result
}
