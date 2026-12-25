//! Platform operations and the three task entry points. The callbacks
//! simulate a finite RTOS schedule in the standalone host witnesses.
use super::{supervisor::Supervisor, *};

pub(super) struct Board<'a> {
    pub(super) pair: &'a startup::Pair,
    pub(super) ports: [core::cell::Cell<port::Port>; 2],
    #[cfg(not(target_arch = "xtensa"))]
    pub(super) direct: bool,
    #[cfg(not(target_arch = "xtensa"))]
    service: extern "C" fn(u8, u32, u32, Option<&Lifecycle>) -> i32,
}
#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
unsafe extern "C" {
    #[link_name = "coffee_uart_pending_rx"]
    pub(super) safe fn pending_rx(port: u32, bytes: &mut u32) -> bool;
    #[link_name = "coffee_uart_pop_command"]
    pub(super) safe fn pop_command(port: u32, ticket: &mut u32) -> bool;
    safe fn coffee_uart_supervisor_io(op: u8, port: u32, timeout_ms: u32) -> i32;
}

#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
fn driver(op: u8, port: u32, ms: u32) -> i32 {
    lease_adapter::supervisor(op, port, ms)
        .unwrap_or_else(|| coffee_uart_supervisor_io(op, port, ms))
}

impl Board<'_> {
    pub(super) fn io(&self, op: u8, port: u32, ms: u32) -> i32 {
        #[cfg(not(target_arch = "xtensa"))]
        return (self.service)(op, port, ms, None);
        #[cfg(target_arch = "xtensa")]
        driver(op, port, ms)
    }

    pub(super) fn publish(&self, view: &Lifecycle) {
        #[cfg(target_arch = "xtensa")]
        crate::transport::run_adapter::publish(view);
        #[cfg(not(target_arch = "xtensa"))]
        (self.service)(PUBLISH, 0, 0, Some(view));
    }
}

#[cfg(all(not(target_arch = "xtensa"), feature = "workspace-host"))]
extern "C" fn board_service(op: u8, port: u32, ms: u32, view: Option<&Lifecycle>) -> i32 {
    if let Some(view) = view {
        crate::transport::run_adapter::publish(view);
        return OK;
    }
    driver(op, port, ms)
}

#[cfg(any(target_arch = "xtensa", feature = "workspace-host"))]
#[unsafe(no_mangle)]
pub extern "C" fn coffee_uart_supervisor_task(_: Context) {
    Supervisor::supervise(Board {
        pair: &startup::boot::PAIR,
        #[cfg(not(target_arch = "xtensa"))]
        service: board_service,
        #[cfg(not(target_arch = "xtensa"))]
        direct: false,
        ports: Default::default(),
    });
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub extern "C" fn coffee_test_uart_supervisor(
    service: extern "C" fn(u8, u32, u32, Option<&Lifecycle>) -> i32,
) {
    Supervisor::supervise(Board {
        pair: &startup::Pair::preclaimed(),
        service,
        ports: Default::default(),
        direct: true,
    });
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
pub extern "C" fn coffee_test_uart_supervisor_ports(
    service: extern "C" fn(u8, u32, u32, Option<&Lifecycle>) -> i32,
) {
    Supervisor::supervise(Board {
        pair: &startup::Pair::preclaimed(),
        service,
        ports: Default::default(),
        direct: false,
    });
}
