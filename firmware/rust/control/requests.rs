//! Client commands. A wait grants no authority. Check the session again
//! at commit, before even looking up the request in its receipt ledger.
#![forbid(unsafe_code)]
use super::{
    ledger::{Entry, Failure},
    request_adapter as port, signal_adapter as signal, *,
};

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Error {
    Ok = 0,
    #[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
    InvalidSession = 1,
    #[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
    NotRunning = 2,
    #[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
    Identity = 3,
    #[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
    Rejected = 4,
    Busy = 5,
    Stale = 6,
    Digest = 7,
    Request = 8,
    TxLock = 9,
    Unsettled = 10,
    Barrier = 11,
    BarrierLost = 12,
    Poll = 13,
}

pub(super) type Result<T = ()> = core::result::Result<T, Error>;
pub(super) const PUBLISH: u8 = 1;
const INJECT: u8 = 2;
const RENEW: u8 = 3;
const CLOSE: u8 = 4;
pub(super) const SERVICE: u8 = 5;

pub(super) fn digest(op: u8, meta: &[u8], payload: &[u8], out: &mut [u8; 32]) -> Result {
    let a = u32::try_from(meta.len())
        .map_err(|_| Error::Digest)?
        .to_le_bytes();
    let b = u32::try_from(payload.len())
        .map_err(|_| Error::Digest)?
        .to_le_bytes();
    let prefix = [op, a[0], a[1], a[2], a[3], b[0], b[1], b[2], b[3]];
    port::hash(&prefix, meta, payload, out)
        .then_some(())
        .ok_or(Error::Digest)
}

pub(super) fn check(c: &Core, session: &[u8]) -> Result {
    (!session.is_empty() && matches_id(&c.session.session_id, session))
        .then_some(())
        .ok_or(Error::Stale)
}

pub(super) struct Request<'a> {
    pub session: &'a [u8],
    pub id: u32,
    pub out: &'a mut RequestReceipt,
}

fn enabled(bits: &[bool; 2]) -> u8 {
    u8::from(bits[LCC]) | (u8::from(bits[GICAR]) << 1)
}

impl Request<'_> {
    fn commit(
        &mut self,
        operation: u8,
        fingerprint: &[u8; 32],
        apply: impl FnOnce(&mut Core, &mut RequestReceipt, u64) -> u32,
    ) -> Result {
        signal::transaction(|c, ledger| {
            if let Err(stale) = check(c, self.session) {
                return (Err(stale), false);
            }
            let publish = matches!(operation, PUBLISH | SERVICE | CLOSE);
            let result = match ledger.begin(self.session, operation, self.id, fingerprint) {
                Err(Failure::Session) => Err(Error::Stale),
                Err(Failure::Conflict | Failure::TooOld) => Err(Error::Request),
                Ok(Entry::Duplicate(prior)) => {
                    *self.out = *prior;
                    self.out.duplicate = true;
                    Ok(())
                }
                Ok(Entry::New(slot)) => {
                    let code = apply(c, slot, signal::now());
                    slot.generation = if operation == SERVICE {
                        c.service_generation
                    } else {
                        c.plan().generation
                    };
                    slot.error = u8::from(code != OK);
                    slot.state = match (code, operation) {
                        (OK, INJECT) => 3,
                        (OK, CLOSE) => 8,
                        (OK, _) => 2,
                        _ => 7,
                    };
                    *self.out = *slot;
                    if operation == CLOSE {
                        for direction in 0..2 {
                            sync_receipt(c, ledger, direction);
                        }
                    }
                    Ok(())
                }
            };
            (result, publish)
        })
        .ok_or(Error::Busy)?
    }

    fn initial(&self, read: impl FnOnce(&Core) -> u8) -> Result<u8> {
        signal::locked(false, |core| check(core, self.session).map(|_| read(core)))
            .ok_or(Error::Busy)?
    }

    pub(super) fn publish(&mut self, expected: u32, plan: &Plan, hash: &[u8; 32]) -> Result {
        self.initial(|_| 0)?;
        let claim = enabled(&plan.enabled);
        if !signal::reserve(claim) {
            return Err(Error::Barrier);
        }
        // Acquire old and proposed directions in a fixed order. Another
        // submitter can run between settlement and taking the transmit locks.
        let mask = claim | port::owned();
        let mut locks = TxLocks(0);
        let mut result = Err(Error::Unsettled);
        for _ in 0..3 {
            if !signal::settle(claim) {
                break;
            }
            if !locks.acquire(mask) {
                result = Err(Error::TxLock);
                break;
            }
            if !port::settled(claim) {
                locks.release();
                continue;
            }
            result = self.commit(PUBLISH, hash, |c, _, now| c.publish(plan, expected, now));
            break;
        }
        let admitted = !matches!(
            result,
            Err(Error::Busy | Error::Stale | Error::TxLock | Error::Unsettled)
        );
        if !admitted {
            locks.release();
        }
        if claim != 0 && !signal::finish(claim) && admitted {
            return Err(Error::Barrier);
        }
        result
    }

    pub(super) fn service(&mut self, r: &ServiceRequest, hash: &[u8; 32]) -> Result {
        let mask = self.initial(|c| {
            let claim = enabled(&r.enabled);
            if matches!(r.operation, 1 | 2) {
                claim
            } else {
                claim | runtime::coffee_control_owner_mask(c, r.owner_id)
            }
        })?;
        if !signal::reserve(mask) {
            return Err(Error::Barrier);
        }
        let result = if mask != 0 && !signal::settle(mask) {
            Err(Error::Unsettled)
        } else {
            self.commit(SERVICE, hash, |c, slot, now| {
                let code = service(c, r, now, &mut slot.lease_expires_us);
                if code != OK {
                    slot.lease_expires_us = 0;
                }
                slot.control_result = code as u8;
                code
            })
        };
        if mask != 0 && !signal::finish(mask) && matches!(result, Ok(()) | Err(Error::Request)) {
            return Err(Error::BarrierLost);
        }
        result?;
        if !self.out.duplicate && r.operation == 5 && self.out.control_result == OK as u8 {
            signal::notify();
        }
        Ok(())
    }

    pub(super) fn inject(&mut self, direction: u32, frame: &[u8], ms: u32) -> Result {
        let a = ms.to_le_bytes();
        let b = (frame.len() as u32).to_le_bytes();
        let meta = [
            direction as u8,
            a[0],
            a[1],
            a[2],
            a[3],
            b[0],
            b[1],
            b[2],
            b[3],
        ];
        let mut hash = [0; 32];
        digest(INJECT, &meta, frame, &mut hash)?;
        self.commit(INJECT, &hash, |c, slot, now| {
            slot.direction = direction as u8;
            c.inject(direction as usize, frame, slot.request_id, now, ms)
        })
    }

    pub(super) fn renew(&mut self, ms: u32) -> Result {
        let mut hash = [0; 32];
        digest(RENEW, &ms.to_le_bytes(), &[], &mut hash)?;
        self.commit(RENEW, &hash, |c, slot, now| {
            c.renew(now, ms, &mut slot.lease_expires_us)
        })
    }

    #[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
    pub(super) fn close(&mut self) -> Result {
        let mut id = [0; 64];
        copy_id(&mut id, self.session);
        crate::client_adapter::workspace::revoke(
            &id,
            c"explicit_close",
            c"coffee_uart.control_close",
        );
        let mut hash = [0; 32];
        digest(CLOSE, &[], &[], &mut hash)?;
        self.commit(CLOSE, &hash, |c, slot, _| {
            slot.lease_expires_us = c.session.lease_expires_us;
            if !c.session.active {
                return SESSION;
            }
            c.close();
            OK
        })?;
        if self.out.duplicate || self.out.error == 0 {
            signal::notify();
        }
        Ok(())
    }

    pub(super) fn receipt(&mut self) -> Result {
        signal::transaction(|c, ledger| {
            let status = check(c, self.session);
            if status.is_ok()
                && ledger.matches(self.session)
                && self.id != 0
                && let Some(slot) = ledger.find(self.id)
            {
                *self.out = *slot;
            } else {
                self.out.clear();
                self.out.request_id = self.id;
                self.out.generation = c.plan().generation;
                if status.is_ok() && self.id <= ledger.watermark {
                    self.out.error = 6;
                }
            }
            (status, false)
        })
        .ok_or(Error::Busy)?
    }
}

struct TxLocks(u8);
impl TxLocks {
    fn acquire(&mut self, mask: u8) -> bool {
        for direction in 0..2 {
            if mask & (1 << direction) == 0 {
                continue;
            }
            if !port::transmit(1 - direction, true) {
                return false;
            }
            self.0 |= 1 << direction;
        }
        true
    }
    fn release(&mut self) {
        for direction in 0..2 {
            if self.0 & (1 << direction) != 0 {
                port::transmit(1 - direction, false);
            }
        }
        self.0 = 0;
    }
}
impl Drop for TxLocks {
    fn drop(&mut self) {
        self.release();
    }
}

// Keep selection excluded through both admissions. A refused pump edge
// must invalidate the signal program before another frame can select it.
fn service(c: &mut Core, r: &ServiceRequest, now: u64, expiry: &mut u64) -> u32 {
    let (offset, mask) = protocol::BREW_BUTTON;
    if r.auto_stop && !runtime::coffee_control_auto_stop_valid(c, r, offset as u8, mask) {
        return INVALID;
    }
    let code = c.apply_service(r, now, expiry);
    if code != OK || !r.auto_stop {
        return code;
    }
    let admitted = signal::now();
    if port::admit(r, admitted) {
        return OK;
    }
    match cancel(c, r.owner_id, admitted) {
        OK => INVALID,
        err => err,
    }
}

fn cancel(c: &mut Core, owner: u32, now: u64) -> u32 {
    if let Err(code) = c.admit_owner(owner, now) {
        return code;
    }
    c.cancel_owner(owner)
}
pub(crate) fn cancel_stop(owner: u32) -> bool {
    owner != 0
        && signal::transaction(|c, _| {
            let done = c.session.active && cancel(c, owner, signal::now()) == OK;
            (done, done)
        })
        .unwrap_or(false)
}

#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
pub(super) fn open(
    session: &crate::client::Session,
    runtime: &crate::client::Id,
    profile: &crate::client::Id,
    lease_ms: u32,
    service: bool,
    out: &mut u32,
) -> Result {
    use crate::client_adapter::workspace;
    crate::client::session_id(session).ok_or(Error::InvalidSession)?;
    let authorize = || {
        workspace::with_run(|client, run| {
            if !client.running(port::lifecycle(), run) {
                return Err(Error::NotRunning);
            }
            if !client.may_open(session, workspace::profile(), runtime, profile) {
                return Err(Error::Identity);
            }
            Ok(run.generation())
        })
    };
    let generation = authorize()?;
    let wake = signal::transaction(|c, ledger| {
        let status = authorize().and_then(|current| {
            if current != generation {
                return Err(Error::NotRunning);
            }
            let request = admission::Request {
                session,
                runtime,
                profile,
                generation,
                lease_ms,
                service,
            };
            let wake = c
                .admit(ledger, request, signal::now())
                .ok_or(Error::Rejected)?;
            workspace::locked(|client| client.opened(session));
            Ok(wake)
        });
        (status, true)
    })
    .ok_or(Error::Busy)??;
    if wake {
        signal::notify();
    }
    *out = generation;
    Ok(())
}
pub(super) fn status(session: &[u8], out: &mut MaybeUninit<runtime::Status>) -> Result {
    signal::locked(false, |core| {
        check(core, session)?;
        runtime::coffee_control_snapshot(core, signal::now(), out);
        Ok(())
    })
    .ok_or(Error::Busy)?
}
pub(super) fn poll(session: &[u8], limit: u8, out: &mut MaybeUninit<Poll>) -> Result {
    signal::locked(false, |core| {
        check(core, session)?;
        (authority::coffee_control_poll(Some(core), limit, Some(out)) == OK)
            .then_some(())
            .ok_or(Error::Poll)
    })
    .ok_or(Error::Busy)?
}
