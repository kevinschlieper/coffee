//! One management producer at a time. Only the worker completes a request.
//! Expiry of the producer's wait never makes the storage reusable.
#![forbid(unsafe_code)]
use super::mail_adapter as port;
use super::{
    CMD_ARM, CMD_CONFIGURE, CMD_PREHEAT_CONFIGURE, CMD_STEAM_CONFIGURE, CMD_WEIGHT_STOP, Command,
    Config, Gains, Revocation, Status, copy_text, text,
};
use core::{
    mem::MaybeUninit,
    sync::atomic::{AtomicBool, Ordering},
};

static STARTING: AtomicBool = AtomicBool::new(false);

// A competing launch cannot consume a driver's result or clean up
// handles while the initiating client is between platform calls.
#[inline(never)]
pub(crate) fn start(create_failed: &mut bool) -> bool {
    *create_failed = false;
    if STARTING.swap(true, Ordering::Acquire) {
        return false;
    }
    let result = port::locked(Mailbox::begin) || launch(create_failed);
    STARTING.store(false, Ordering::Release);
    result
}

fn launch(create_failed: &mut bool) -> bool {
    let Some(events) = port::Handoff::allocate() else {
        return port::locked(|state| state.failure("brew_event_batch_unavailable"));
    };
    port::initialize_epoch();
    let Some(mutex) = port::Reservation::create() else {
        return port::locked(|state| state.failure("brew_management_lock_unavailable"));
    };
    port::locked(|state| copy_text(&mut state.status.reason, "awaiting_configuration"));
    let worker = match mutex.launch(events) {
        Ok(worker) => worker,
        Err(events) => {
            *create_failed = true;
            drop(events);
            return port::locked(|state| state.failure("brew_task_start_failed"));
        }
    };
    // FreeRTOS may already have run the task. Preserve its published
    // snapshot and any revocation that arrived during creation.
    port::locked(|state| state.worker = Some(worker));
    true
}

#[repr(u32)]
pub(super) enum ResultCode {
    Ok = 0,
    Busy = 1,
    Timeout = 2,
    Unavailable = 3,
    Failed = 4,
    InvalidConfig = 5,
}

impl Config {
    // All three commands carry the same serialized PID settings. Each
    // closed range also rejects NaNs and infinities.
    fn valid_settings(&self) -> bool {
        super::super::steam::valid(&Gains {
            target: self.target_temperature_c,
            kp: self.kp,
            ki: self.ki,
            kd: self.kd,
        }) && (0.0..=30.0).contains(&self.e_c)
            && self.target_temperature_c + self.e_c <= 150.0
            && (0.1..=20.0).contains(&self.flow_ml_s)
    }
}

fn wait(id: u32, mut remaining: u32) -> ResultCode {
    loop {
        match port::receipt(id) {
            0 if remaining == 0 => return ResultCode::Timeout,
            0 => {
                remaining -= 1;
                port::pause();
            }
            1.. => return ResultCode::Ok,
            _ => return ResultCode::Failed,
        }
    }
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) fn submit_reset(request: &Command, timeout: u32) -> u32 {
    command(request, timeout, None, None) as u32
}

#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
pub(crate) fn revoke_session(
    id: &crate::client::Session,
    reason: &core::ffi::CStr,
    source: &core::ffi::CStr,
) {
    revoke(text(id), Some(reason.to_bytes()), Some(source.to_bytes()));
}

#[inline(never)]
pub(super) fn command(
    input: &Command,
    timeout: u32,
    status: Option<&mut MaybeUninit<Status>>,
    revoked: Option<&mut MaybeUninit<Revocation>>,
) -> ResultCode {
    // Reject invalid inputs before waiting for a worker or reserving
    // an id. Only this producer can publish to the command slot.
    if matches!(
        input.kind,
        CMD_CONFIGURE | CMD_STEAM_CONFIGURE | CMD_PREHEAT_CONFIGURE
    ) && !input.config.valid_settings()
    {
        return ResultCode::InvalidConfig;
    }
    let Some(worker) = port::locked(|state| state.worker) else {
        return ResultCode::Unavailable;
    };
    let Some(producer) = worker.acquire(timeout) else {
        return ResultCode::Busy;
    };
    let id = producer.submit(input);
    if id == 0 {
        ResultCode::Busy
    } else {
        let result = wait(id, timeout);
        port::coffee_brew_runtime_snapshot(status, revoked);
        result
    }
}

#[inline(never)]
pub(super) fn revoke(id: &[u8], reason: Option<&[u8]>, source: Option<&[u8]>) {
    if id.is_empty() || id.len() >= Revocation::EMPTY.session_id.len() {
        return;
    }
    let mut record = Revocation::EMPTY;
    record.monotonic_us = super::io::now();
    copy_text(&mut record.session_id, id);
    copy_text(&mut record.reason, reason.unwrap_or(b"unspecified"));
    copy_text(&mut record.source, source.unwrap_or(b"unspecified"));
    port::cancel(&record);
}

pub(super) struct Mailbox {
    pub(super) status: Status,
    pub(super) revoked: Revocation,
    pub(super) epoch: u32,
    pub(super) worker: Option<port::Worker>,
    next: u32,
    armed: [u8; 64],
    completed: u32,
    result: i32,
}
impl Mailbox {
    pub(super) const NEW: Self = Self {
        status: Status::EMPTY,
        revoked: Revocation::EMPTY,
        epoch: 0,
        worker: None,
        next: 0,
        armed: [0; 64],
        completed: 0,
        result: 0,
    };

    #[cfg(feature = "brew-host")]
    pub(super) fn ready_for_test(&mut self, worker: port::Worker) {
        *self = Self::NEW;
        self.begin();
        self.epoch = 1;
        self.worker = Some(worker);
    }

    fn begin(&mut self) -> bool {
        if self.worker.is_some() {
            return true;
        }
        self.status = Status::EMPTY;
        self.status.steam_target_temperature_c = 140.0;
        self.status.sensor_age_ms = u32::MAX;
        false
    }

    fn failure(&mut self, message: &str) -> bool {
        copy_text(&mut self.status.reason, message);
        self.status.phase = 8;
        false
    }

    pub(super) fn submit(&mut self, command: &mut Command, input: &Command) -> u32 {
        if self.worker.is_none() {
            return 0;
        }
        self.next = self.next.wrapping_add(1).max(1);
        *command = *input;
        command.request_id = self.next;
        if matches!(command.kind, CMD_ARM | CMD_WEIGHT_STOP) {
            command.epoch = self.epoch;
        }
        self.next
    }

    pub(super) fn publish(&mut self, status: &Status, complete: bool) {
        self.status = *status;
        if complete {
            self.completed = status.command_id;
            self.result = status.command_result;
        }
    }

    pub(super) fn receipt(&self, id: u32) -> i32 {
        if id != self.completed {
            0
        } else if self.result == 0 {
            1
        } else {
            -1
        }
    }

    pub(super) fn arm(&mut self, command: &Command) -> bool {
        if command.epoch != self.epoch {
            return false;
        }
        self.armed = command.session_id;
        true
    }

    pub(super) fn disarm(&mut self) {
        self.armed[0] = 0;
    }

    pub(super) fn revoke(&mut self, record: &Revocation, pending: Option<&Command>) -> bool {
        let session = text(&record.session_id);
        let matches = pending.is_some_and(|command| {
            command.kind == CMD_ARM
                && command.epoch == self.epoch
                && text(&command.session_id) == session
        });
        if session.is_empty() || (!matches && text(&self.armed) != session) {
            return false;
        }
        let count = self.revoked.count.saturating_add(1);
        self.revoked = *record;
        self.revoked.count = count;
        self.revoked.epoch = self.epoch;
        self.disarm();
        self.epoch = self.epoch.wrapping_add(1);
        true
    }
}
