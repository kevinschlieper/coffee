//! Session leases, two-bank plan publication and one outstanding injection
//! per direction. A frame keeps its original bank pinned until completion.
#![forbid(unsafe_code)]
use super::*;

impl Core {
    pub(super) fn clear_owners(&mut self) {
        self.owners.clear();
        self.service_descriptors.clear();
        self.service_descriptor_set = [false; 2];
        self.service_mode = false;
    }

    pub(super) fn revoke(&mut self, expired: bool) {
        self.session.active = false;
        self.session.expired = expired;
        self.session.service_session = false;
        self.clear_owners();
    }

    pub(super) fn live(&mut self, now: u64) -> bool {
        if self.session.active && now >= self.session.lease_expires_us {
            self.session.expiry_service_delay_us = now - self.session.lease_expires_us;
            self.revoke(true);
        }
        self.session.active && !self.session.expired
    }

    pub(super) fn record_consumption(&mut self, d: usize, id: u32, count: u8) {
        if let Some(entry) = consumed(&mut self.consumed_ids, self.consumed_id_count, d, id) {
            entry.applied_count = entry.applied_count.max(count);
            for bank in &mut self.banks {
                let p = &mut bank.plan;
                let Some(rules) = p.rules.get_mut(d) else {
                    return;
                };
                for rule in rules.iter_mut().take(p.rule_count[d] as usize) {
                    if rule.id == id {
                        rule.applied_count = rule.applied_count.max(entry.applied_count);
                    }
                }
            }
        }
    }

    pub(super) fn publish(&mut self, plan: &Plan, expected: u32, now: u64) -> u32 {
        if !plan.valid() {
            return INVALID;
        }
        if !self.live(now) {
            return EXPIRED;
        }
        self.expire_water(now);
        if self.service_mode || self.session.service_session {
            return BUSY;
        }
        if expected != self.plan().generation {
            return GENERATION;
        }
        let water = &self.steam_water;
        if water.active && plan.conflicts(&water.masks)
            || self.preinfusion.held() && plan.conflicts(&self.preinfusion.masks())
        {
            return CONFLICT;
        }
        if water.active {
            for d in 0..2 {
                if plan.enabled[d] && !water.descriptors[d].same(&plan.descriptors[d]) {
                    return CONFLICT;
                }
            }
        }
        for d in 0..2 {
            if plan.enabled[d]
                && self.session_descriptor_set[d]
                && !self.session_descriptors[d].same(&plan.descriptors[d])
            {
                return PROFILE;
            }
        }
        let inactive = 1 - self.active();
        let Some(bank) = self.banks.get_mut(inactive) else {
            return INVALID;
        };
        if bank.references != 0 {
            return BUSY;
        }
        // Stage into the unused bank. Failure leaves the active plan and
        // consumption history untouched. The bank is too large for the stack.
        let next = &mut bank.plan;
        *next = *plan;
        next.generation = expected.wrapping_add(1);
        if next.generation == 0 {
            return CAPACITY;
        }
        let mut count = self.consumed_id_count;
        // New entries are appended after the committed count. Roll back
        // those entries on capacity failure before making the bank visible.
        for d in 0..2 {
            for rule in next.rules[d].iter_mut().take(next.rule_count[d] as usize) {
                if let Some(entry) = consumed(&mut self.consumed_ids, count, d, rule.id) {
                    rule.applied_count = entry.applied_count;
                } else if rule.max_applications != 0 {
                    let Some(slot) = self.consumed_ids.get_mut(count as usize) else {
                        for added in self
                            .consumed_ids
                            .iter_mut()
                            .skip(self.consumed_id_count as usize)
                        {
                            added.used = false;
                            added.direction = 0;
                            added.rule_id = 0;
                            added.applied_count = 0;
                        }
                        return CAPACITY;
                    };
                    *slot = ConsumedId {
                        used: true,
                        direction: d as u8,
                        rule_id: rule.id,
                        applied_count: 0,
                    };
                    count += 1;
                }
            }
        }
        self.consumed_id_count = count;
        self.active_bank = inactive as u8;
        for d in 0..2 {
            if next.enabled[d] && !self.session_descriptor_set[d] {
                self.session_descriptors[d] = next.descriptors[d];
                self.session_descriptor_set[d] = true;
            }
        }
        OK
    }
}

fn consumed(history: &mut [ConsumedId], count: u8, d: usize, id: u32) -> Option<&mut ConsumedId> {
    history
        .iter_mut()
        .take(count as usize)
        .find(|e| e.used && e.direction as usize == d && e.rule_id == id)
}

impl Core {
    pub(super) fn close(&mut self) {
        self.revoke(false);
        for cmd in &mut self.injections {
            if cmd.pending {
                cmd.pending = false;
                cmd.state = 4;
                cmd.error = 2;
            }
        }
    }
}

impl Core {
    pub(super) fn renew(&mut self, now: u64, ms: u32, expiry: &mut u64) -> u32 {
        if !lease(ms) {
            return INVALID;
        }
        let c = self;
        if !c.live(now) {
            return EXPIRED;
        }
        c.session.lease_expires_us = deadline(now, ms);
        *expiry = c.session.lease_expires_us;
        OK
    }

    pub(super) fn inject(
        &mut self,
        d: usize,
        frame: &[u8],
        request: u32,
        now: u64,
        ms: u32,
    ) -> u32 {
        if d >= 2 || request == 0 || !lease(ms) {
            return INVALID;
        }
        let len = frame.len();
        let c = self;
        if !c.live(now) {
            return EXPIRED;
        }
        if c.session.service_session {
            return BUSY;
        }
        let p = c.plan();
        let descriptor = &p.descriptors[d];
        if !p.enabled[d] || !descriptor.valid() || len != descriptor.length as usize {
            return INVALID;
        }
        if !descriptor.accepts(frame) {
            return INVALID;
        }
        let cmd = &mut c.injections[d];
        if cmd.pending {
            return BUSY;
        }
        cmd.clear();
        cmd.pending = true;
        cmd.request_id = request;
        cmd.deadline_us = deadline(now, ms);
        cmd.state = 1;
        cmd.length = len as u8;
        let _ = copy_prefix(&mut cmd.bytes, frame);
        OK
    }
}
impl Core {
    pub(crate) fn take_injection<'a>(
        &mut self,
        direction: u32,
        boundary: u32,
        now: u64,
        out: &'a mut MaybeUninit<Event>,
    ) -> Option<&'a mut Event> {
        let d = direction as usize;
        if d >= 2 || boundary == 0 || !self.injections[d].pending {
            return None;
        }
        let live = self.live(now);
        let generation = self.plan().generation;
        let cmd = &mut self.injections[d];
        if !live || now >= cmd.deadline_us {
            cmd.pending = false;
            cmd.state = 4;
            cmd.error = if now >= cmd.deadline_us { 3 } else { 2 };
            return None;
        }
        let event = Event::empty(out);
        event.ready = true;
        event.control_action = true;
        event.injection = true;
        event.direction = d as u8;
        event.length = cmd.length;
        event.output_length = cmd.length;
        event.request_id = cmd.request_id;
        event.frame_id = boundary;
        event.generation = generation;
        event.rx_us = now;
        event.session_id = self.session.session_id;
        event.original = cmd.bytes;
        event.output = cmd.bytes;
        cmd.pending = false;
        cmd.state = 2;
        cmd.boundary_frame_id = boundary;
        Some(event)
    }
}

pub(crate) fn finish_injection(
    core: Option<&mut Core>,
    direction: u32,
    request: u32,
    enqueued: usize,
    complete: bool,
    cancelled: bool,
) {
    let Some(cmd) = core.and_then(|c| c.injections.get_mut(direction as usize)) else {
        return;
    };
    if cmd.request_id != request {
        return;
    }
    cmd.enqueued = enqueued.min(u16::MAX as usize) as u16;
    cmd.state = if complete { 3 } else { 4 };
    cmd.error = if complete {
        0
    } else if cancelled && enqueued == 0 {
        2
    } else {
        4
    };
}
