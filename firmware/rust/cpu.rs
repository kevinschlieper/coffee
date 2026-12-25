//! One caller can box a detached RTOS sample at a time. The reusable
//! storage belongs to the machine. Role assignments belong to the VM.
#![forbid(unsafe_code)]
use crate::{
    cpu_adapter::{self as driver, Rows},
    snapshots::{CPU_ROLES, CpuReport},
};

pub(super) struct Profiler {
    tasks: [Option<u32>; CPU_ROLES],
    rows: Option<Rows>,
    busy: bool,
}

impl Profiler {
    pub(super) const EMPTY: Self = Self {
        tasks: [None; CPU_ROLES],
        rows: None,
        busy: false,
    };

    pub(super) fn bind(&mut self, role: u8, task: u32) -> bool {
        let Some(slot) = usize::from(role)
            .checked_sub(1)
            .and_then(|i| self.tasks.get_mut(i))
        else {
            return false;
        };
        *slot = Some(task);
        true
    }

    pub(super) fn snapshot(&mut self, out: &mut CpuReport) -> Option<&Rows> {
        out.busy = u8::from(self.busy);
        out.complete = 0;
        if self.busy {
            return None;
        }
        let capacity = out.roles.len() as u32;
        if self.rows.is_none() {
            self.rows = Rows::allocate(capacity);
        }
        let rows = self.rows.as_mut()?;
        out.runtime_id = driver::client();
        out.started_us = driver::clock();
        let complete = rows.collect(out);
        out.snapshot_us = driver::clock().wrapping_sub(out.started_us);
        self.busy = true;
        if complete {
            for (role, task) in out.roles.iter_mut().zip(rows.tasks()) {
                *role = self
                    .tasks
                    .iter()
                    .position(|&id| id == Some(task))
                    .map_or(0, |i| (i + 1) as u8);
            }
            out.complete = 1;
        }
        Some(rows)
    }

    pub(super) fn release(&mut self) {
        self.busy = false;
    }

    pub(super) fn reset(&mut self) {
        self.release();
        self.tasks.fill(None);
    }
}
