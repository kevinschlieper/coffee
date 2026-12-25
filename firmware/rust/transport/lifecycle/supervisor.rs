//! Run both UARTs as a unit. The sole mutable lifecycle lives here, even
//! during a failed join or rollback. Consumers only receive a published view.
#![forbid(unsafe_code)]
use super::{supervisor_adapter::Board, *};

// A slow lock acquisition spends part of the same deadline as the
// hardware drain. Keep the final zero-tick probe at an expired deadline.
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
fn drain(port: u32, ms: u32) -> i32 {
    use crate::transport::tx_adapter as tx;
    let start = tx::coffee_uart_tick_count();
    let budget = tx::ticks(ms);
    if tx::mutex(port, true, budget) != Some(true) {
        return TX_DRAIN;
    }
    let elapsed = tx::coffee_uart_tick_count().wrapping_sub(start);
    let drained = tx::coffee_uart_wait_tx(port, budget.saturating_sub(elapsed));
    if tx::mutex(port, false, 0) == Some(true) && drained {
        OK
    } else {
        TX_DRAIN
    }
}

impl Board<'_> {
    fn perform(&self, op: u8) -> i32 {
        self.command(op, 0, 0)
    }
}

impl Driver for Board<'_> {
    fn command(&self, op: u8, port: u32, ms: u32) -> i32 {
        // The reference trace injects complete port outcomes. Production
        // and the host driver witness both exercise individual operations.
        #[cfg(not(target_arch = "xtensa"))]
        if self.direct {
            return self.io(op, port, ms);
        }
        // Clear event bits only after a successful reset
        // and wake workers only after the new run becomes visible.
        #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
        match op {
            RESET => {
                if !crate::transport::run_adapter::coffee_uart_reset_run() {
                    return BUSY;
                }
                events::reset();
                return OK;
            }
            COMMIT => {
                if !crate::client::workspace::commit() {
                    return BUSY;
                }
                events::commit();
                return OK;
            }
            DRAIN_PORT => return drain(port, ms),
            WAIT_OWNER => return i32::from(events::wait_owner()),
            FAULT_CODE => {
                return crate::client_adapter::workspace::with_run(|_, run| i32::from(run.fault()));
            }
            STOP_WORKERS => {
                crate::client::workspace::stop_workers(0);
                return OK;
            }
            _ => {}
        }
        if op == RESERVE {
            return if self.pair.take() { OK } else { BUSY };
        }
        if op == RELEASE {
            self.pair.park();
            return OK;
        }
        if matches!(op, INSTALL_PORT | DELETE_PORT | CREATE_WORKER) {
            let Some(slot) = self.ports.get(port as usize) else {
                return -1;
            };
            let mut state = slot.get();
            let result = state.service(self, op, port);
            slot.set(state);
            return result;
        }
        self.io(op, port, ms)
    }
}

pub(super) struct Supervisor<'a> {
    board: Board<'a>,
    state: Lifecycle,
}

impl<'a> Supervisor<'a> {
    fn latch_pending(&mut self) {
        let fault = self.board.perform(FAULT_CODE);
        if fault != OK && !self.state.fault_latched {
            self.state.fault(fault);
        }
    }

    fn settle(&mut self) {
        self.state.state = if self.state.fault_latched {
            FAULT
        } else {
            STOPPING
        };
        self.board.publish(&self.state);
        loop {
            self.latch_pending();
            let result = self.state.stop(&self.board, WORKER_MS, DRAIN_MS);
            self.latch_pending();
            if matches!(result, WORKER_STOP | DRIVER_DELETE) && !self.state.fault_latched {
                self.state.fault(result);
            }
            self.board.publish(&self.state);
            if !self.state.held() {
                break;
            }
            self.board.command(RETRY_CLEANUP, 0, 100);
        }
    }

    fn run(&mut self) {
        if self.board.perform(RESET) != OK {
            self.state.fault(BUSY);
            self.board.publish(&self.state);
            return;
        }
        self.board.publish(&self.state.starting_view());
        let result = self.state.start(&self.board);
        self.board.publish(&self.state);
        if result == OK {
            // A stop can race the grants. No start notification was
            // issued if commit lost, so join the leases without waiting.
            let fault_event = if self.board.perform(COMMIT) == OK {
                self.board.perform(WAIT_OWNER)
            } else {
                0
            };
            let fault = self.board.perform(FAULT_CODE);
            if fault != OK || fault_event != 0 {
                self.state.fault(if fault == OK { TX_IO } else { fault });
                self.board.publish(&self.state);
            }
            self.board.perform(STOP_WORKERS);
            self.settle();
        } else if self.state.held() {
            self.state
                .fault(if (BUSY..=INVALID_WRITE).contains(&result) {
                    result
                } else {
                    DRIVER_DELETE
                });
            self.board.publish(&self.state);
            self.settle();
        }
        self.board.publish(&self.state);
    }

    pub(super) fn supervise(board: Board<'a>) {
        let mut owner = Self {
            board,
            state: Lifecycle::new(),
        };
        loop {
            owner.run();
            if owner.board.command(WAIT_RETRY, 0, 5000) == 0 {
                break;
            }
        }
    }
}
