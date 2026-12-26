//! Control updates never hold the publication lock over a delay, a
//! hardware transaction, a flash write, or the next pressure conversion.
use super::*;

impl Pump<'_> {
    pub(super) fn delay(&mut self, us: u64) {
        driver::delay(us);
    }

    pub(super) fn gap(&mut self) {
        while self.last_tx != 0 {
            let elapsed = self.now().saturating_sub(self.last_tx);
            if elapsed >= 100_000 {
                return;
            }
            self.delay(100_000 - elapsed);
        }
    }

    pub(super) fn wait(&mut self, mut deadline: u64, sample: bool) {
        if sample && self.i2c() {
            let next = self.io.pressure.wakeup();
            if next != 0 {
                deadline = deadline.min(next);
            }
        }
        let timeout = if deadline == u64::MAX {
            u64::MAX
        } else {
            deadline.saturating_sub(self.now())
        };
        self.running = driver::wait(timeout);
    }

    fn diagnostics(&mut self) {
        self.io.link.power_diag_sampled_us = self.now();
        let mut sample = PumpPower::EMPTY;
        driver::power(&mut sample);
        let l = &mut self.io.link;
        l.power_diag_valid_mask = sample.flags;
        l.power_diag_error_mask = !sample.flags & 7;
        if sample.flags & 1 != 0 {
            l.power_bus_en_latch = u8::from(sample.expander & 2 != 0);
        }
        if sample.flags & 2 != 0 {
            l.power_battery_present = u8::from(sample.battery & 8 != 0);
            l.power_vbus_present = u8::from(sample.battery & 32 != 0);
        }
        if sample.flags & 4 != 0 {
            l.power_ts_raw = u16::from_be_bytes(sample.ts) & 0x3fff;
            l.power_ts_millivolts = l.power_ts_raw / 2;
            if l.power_ts_raw >= 0x3fff - 32 {
                l.power_diag_error_mask |= 8;
            }
        }
    }

    fn preference(&mut self) {
        let mode = driver::selection(NONE);
        let l = &mut self.io.link;
        l.selected_interface_mode = UART;
        match mode {
            -2 => l.error(b"selection_read_failed"),
            -1 => (),
            1 | 2 => {
                l.selected_interface_mode = mode as u8;
                l.interface_selection_persisted = 1;
            }
            _ => l.error(b"invalid_stored_interface"),
        }
    }

    fn connect(&mut self) -> bool {
        self.boot();
        let ready = self.ready();
        if !ready {
            self.sample();
        }
        let l = &self.io.link;
        let error: &[u8] = if !ready {
            b"interface_init"
        } else if l.interface_connected != 0 {
            b""
        } else if l.interface_error[0] == 0 {
            b"interface_unconfirmed"
        } else {
            &l.interface_error
        };
        Access::worker_available(ready, error);
        self.publish();
        if !ready {
            self.wait(self.now().saturating_add(RETRY_US), true);
        }
        ready
    }

    fn migrate(&mut self, change: Change) {
        let l = &mut self.io.link;
        l.clear(l.interface_mode != I2C);
        l.error(b"");
        match change {
            Change::Cancelled => {
                let message = b"change_cancelled_by_shot";
                l.interface_transition_pending = 0;
                l.error(message);
                Access::cancel_switch(message);
            }
            Change::Select(mode) => {
                l.interface_transition_pending = 1;
                self.publish();
                let result = if !self.prime_safe(false) {
                    Err(b"interface_change_requires_idle" as Error)
                } else if !self.claim() {
                    Err(b"interface_fence_busy" as Error)
                } else {
                    let result = self.select(mode);
                    prime_lease::release(self.io.generation);
                    result
                };
                let l = &mut self.io.link;
                l.interface_transition_pending = 0;
                if let Err(message) = result {
                    l.error(message);
                }
                Access::finish_switch(result.err());
                self.startup_retry = 0;
                self.retry = Retry::default();
            }
        }
        self.publish();
    }

    fn apply(&mut self) {
        let t = &self.io.target;
        if t.active
            && !t
                .shot_id
                .iter()
                .zip(&self.io.last_shot)
                .take_while(|(a, b)| **a != 0 || **b != 0)
                .all(|(a, b)| a == b)
        {
            self.io.last_shot = t.shot_id;
            self.diagnostics();
            self.publish();
        }
        // Snapshot after waiting so a change during the gap replaces the
        // pending value. Consume its ACK even if another change arrives.
        self.gap();
        self.io.target.receipt = PumpReceipt::EMPTY;
        if !Access::target(&mut self.io.target) || self.io.target.receipt.percent > 100 {
            self.publish();
            return;
        }
        let reserved = self.io.target.active && capture::reserve(&self.io.target.shot_id);
        self.io.target.receipt.sent_us = self.now();
        let applied = self.set(self.io.target.receipt.percent).is_ok();
        if applied {
            self.connected();
            Access::acknowledge(self.io.target.receipt.percent);
            self.retry = Retry::default();
        } else {
            if self.i2c() {
                self.io.link.interface_connected = 0;
                if self.io.link.interface_error[0] == 0 {
                    self.io.link.error(SET_NO_ACK);
                }
            } else {
                self.io.link.uart_failure(false, SET_NO_ACK);
            }
            self.publish();
            Access::set_failed();
            self.retry.failed(self.now());
        }
        if reserved {
            if self.io.target.shot_id[0] == 0 || (!applied && self.io.target.receipt.sent_us == 0) {
                capture::complete(&self.io.target.shot_id, None);
            } else {
                let finished = self.now();
                let receipt = &mut self.io.target.receipt;
                receipt.interface_mode = self.io.link.selected_interface_mode;
                receipt.finished_us = finished;
                if applied {
                    receipt.result = 1;
                    receipt.acknowledged_us = finished;
                } else {
                    receipt.result = 2;
                    receipt.retry_deadline_us = self.retry.next;
                }
                capture::complete(&self.io.target.shot_id, Some(receipt));
            }
        }
        if applied {
            self.publish();
        }
    }

    pub(super) fn run(&mut self) {
        self.diagnostics();
        self.preference();
        self.publish();
        while self.running {
            if !self.ready() && !self.connect() {
                continue;
            }
            if let Some(request) = Access::take_switch() {
                self.migrate(request);
                continue;
            }
            let l = &self.io.link;
            if l.selected_interface_mode == I2C
                && (l.interface_mode == NONE || (l.interface_mode == I2C && !l.confirmed()))
            {
                self.probe(I2C);
                self.publish();
            }
            let target = Access::target(&mut self.io.target);
            let retry = self.io.target.uncertain && self.retry.next > self.now();
            if !self.i2c() || !target {
                self.sample();
            }
            let l = &self.io.link;
            if retry {
                self.wait(self.retry.next, !target);
            } else if l.interface_mode != NONE && l.interface_mode != l.selected_interface_mode {
                self.mismatch();
                self.wait(self.now().saturating_add(RETRY_US), !target);
            } else if target {
                self.apply();
            } else {
                self.startup();
            }
        }
    }
}
