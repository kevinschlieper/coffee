//! A service operation runs on the identified session, under the same
//! mutex as frame selection. No step or ownership reference escapes.
#![forbid(unsafe_code)]
use super::*;

impl Core {
    pub(super) fn admit_owner(&mut self, owner: u32, now: u64) -> Result<(), u32> {
        if owner == 0 {
            return Err(INVALID);
        }
        if !self.live(now) {
            return Err(EXPIRED);
        }
        self.expire_owners(now);
        Ok(())
    }

    pub(super) fn cancel_owner(&mut self, owner: u32) -> u32 {
        let c = self;
        let Some(o) = c
            .owners
            .iter_mut()
            .find(|o| o.active && o.owner_id == owner)
        else {
            return SESSION;
        };
        if c.service_generation == u32::MAX || o.cancel_generation.contains(&u32::MAX) {
            return CAPACITY;
        }
        for g in &mut o.cancel_generation {
            *g += 1;
        }
        for p in &mut o.programs {
            p.clear();
        }
        c.service_generation += 1;
        OK
    }

    pub(super) fn apply_service(&mut self, r: &ServiceRequest, now: u64, out: &mut u64) -> u32 {
        let owner = r.owner_id;
        let d = r.direction as usize;
        match r.operation {
            1 | 4 if !lease(r.lease_ms) => return INVALID,
            2 => {
                if d >= 2 {
                    return INVALID;
                }
                let Some(slot) = self.owners.iter().find(|o| o.active && o.owner_id == owner)
                else {
                    return PROFILE;
                };
                if !slot.enabled[d] || !slot.descriptors[d].same(&r.descriptors[d]) {
                    return PROFILE;
                }
                if !(1..=8).contains(&r.step_count) || (r.hold && (r.repeat || r.step_count != 1)) {
                    return INVALID;
                }
            }
            1 | 3..=5 => {}
            _ => return INVALID,
        }
        if let Err(code) = self.admit_owner(owner, now) {
            return code;
        }
        match r.operation {
            1 => self.claim(owner, &r.enabled, &r.descriptors, &r.masks, now, r.lease_ms),
            2 => {
                let Some(steps) = r.steps.get(..r.step_count as usize) else {
                    return INVALID;
                };
                self.program(owner, d, r.after_frames, r.repeat, r.hold, steps)
            }
            3 => self.cancel_owner(owner),
            4 => {
                let Some(expiry) = self.extend_owner(owner, now, r.lease_ms) else {
                    return EXPIRED;
                };
                *out = expiry;
                OK
            }
            5 => self.remove_owner(owner),
            _ => INVALID,
        }
    }
}
