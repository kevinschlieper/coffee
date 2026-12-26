//! One task owns both transports on the shared pins. Only commands and
//! detached readings cross the board boundary.
#![forbid(unsafe_code)]
mod dimmer;
mod startup;
mod worker;

pub(super) use super::port_adapter::readings;
use super::port_adapter::{self as driver, Adc, Bus, Dimmer};
use crate::{
    pressure::{Acquisition, Event, Status},
    snapshots::{Link, PumpPower, PumpReceipt, PumpTurn},
};
use core::mem::MaybeUninit;
#[cfg(any(target_arch = "xtensa", feature = "pump-api-host"))]
pub(super) use dimmer::pending;

include!(concat!(env!("OUT_DIR"), "/dimmer_commands.rs"));

pub(super) const TRANSMIT: u8 = TX;

type Error = &'static [u8];
type Result<T> = core::result::Result<T, Error>;
const NONE: u8 = 0;
pub(super) const I2C: u8 = 1;
pub(super) const UART: u8 = 2;
const RETRY_US: u64 = 10_000_000;
const PREEMPTED: Error = b"interface_change_preempted";
pub(super) const SET_NO_ACK: Error = b"set_no_ack";

pub(super) fn copy(dst: &mut [u8], src: &[u8]) {
    for (out, byte) in dst.iter_mut().zip(src.iter().chain(core::iter::once(&0))) {
        *out = *byte;
        if *byte == 0 {
            break;
        }
    }
    if let Some(last) = dst.last_mut() {
        *last = 0;
    }
}

#[derive(Default)]
struct Retry {
    failures: u8,
    next: u64,
}

impl Retry {
    fn failed(&mut self, now: u64) {
        self.failures = self.failures.saturating_add(1);
        let shift = self.failures - 1;
        let delay = if shift > 50 {
            u64::MAX
        } else {
            10_000u64 << shift
        };
        self.next = now.saturating_add(delay);
    }
}

enum Port {
    Closed,
    Installed,
    Uart,
    Ready(Bus, Dimmer, Option<Adc>),
    RemovingDimmer(Bus, Dimmer),
    RemovingBus(Bus),
    ResettingPins,
    RemovingAdc(Bus, Dimmer, Adc),
}

struct Pump<'a> {
    io: &'a mut Buffers,
    last_tx: u64,
    startup_retry: u64,
    last_failure: Error,
    retry: Retry,
    running: bool,
    port: Port,
}

impl Pump<'_> {
    fn close(&mut self) -> bool {
        use Port::*;
        // Leave Ready *before* tearing down. Each successful transition drops
        // exactly the handle the driver consumed. Retry from the first failure.
        loop {
            let (next, failed) = match core::mem::replace(&mut self.port, Closed) {
                Closed => return true,
                Installed | Uart => {
                    let _ = driver::uart(FLUSH, 0);
                    if driver::uart(DELETE, 0) != 0 {
                        (ResettingPins, false)
                    } else {
                        // Never issue a transfer on a partially removed port.
                        (Installed, true)
                    }
                }
                Ready(b, m, Some(a)) => (RemovingAdc(b, m, a), false),
                Ready(b, m, None) => (RemovingDimmer(b, m), false),
                RemovingAdc(b, m, a) => match a.remove() {
                    Ok(()) => (RemovingDimmer(b, m), false),
                    Err(a) => (RemovingAdc(b, m, a), true),
                },
                RemovingDimmer(b, m) => match m.remove() {
                    Ok(()) => (RemovingBus(b), false),
                    Err(m) => (RemovingDimmer(b, m), true),
                },
                RemovingBus(b) => match b.destroy() {
                    Ok(()) => (ResettingPins, false),
                    Err(b) => (RemovingBus(b), true),
                },
                ResettingPins => {
                    if driver::reset_pins() {
                        (Closed, false)
                    } else {
                        (ResettingPins, true)
                    }
                }
            };
            self.port = next;
            if failed {
                return false;
            }
        }
    }

    fn open(&mut self) -> bool {
        if matches!(self.port, Port::Ready(..)) {
            return true;
        }
        if !self.close() {
            return false;
        }
        let Some(bus) = Bus::create() else {
            return false;
        };
        let Some(dimmer) = bus.dimmer() else {
            self.port = Port::RemovingBus(bus);
            self.close();
            return false;
        };
        // A missing ADC is a pressure fault, not a dimmer startup failure.
        let adc = bus.adc();
        self.io.pressure.attached();
        self.port = Port::Ready(bus, dimmer, adc);
        true
    }
}

pub(super) struct Buffers {
    turn: PumpTurn,
    link: Link,
    last_shot: [u8; PumpTurn::EMPTY.shot_id.len()],
    pressure: Acquisition,
    status: Status,
    event: Event,
}

// Temporary aggregate initialization must finish before the long-lived
// task frame enters the verification and calibration paths.
#[inline(never)]
fn initialize(slot: &mut MaybeUninit<Buffers>) -> &mut Buffers {
    slot.write(Buffers {
        link: Link::EMPTY,
        turn: PumpTurn::EMPTY,
        last_shot: [0; PumpTurn::EMPTY.shot_id.len()],
        pressure: Acquisition::new(),
        status: Status::EMPTY,
        event: Event::EMPTY,
    })
}

// Only a host replay can stop and release the task workspace.
#[inline(always)]
pub(super) fn run(slot: &mut MaybeUninit<Buffers>) -> bool {
    let io = initialize(slot);
    let mut pump = Pump {
        io,
        port: Port::Closed,
        last_tx: 0,
        startup_retry: 0,
        last_failure: b"",
        retry: Retry::default(),
        running: true,
    };
    pump.run();
    #[cfg(not(target_arch = "xtensa"))]
    {
        pump.close()
    }
    #[cfg(target_arch = "xtensa")]
    {
        false
    }
}

impl Pump<'_> {
    fn now(&self) -> u64 {
        driver::clock()
    }

    fn send(&mut self, op: u8) -> i32 {
        #[cfg(any(target_arch = "xtensa", feature = "pump-host"))]
        {
            use super::state::capture_adapter as capture;
            let turn = &self.io.turn;
            match op {
                RESERVE => return i32::from(capture::reserve(&turn.shot_id)),
                DEBUG | CANCEL => {
                    capture::complete(&turn.shot_id, (op == DEBUG).then_some(&turn.receipt));
                    return 0;
                }
                _ => {}
            }
        }
        #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
        {
            use crate::control::prime_lease;
            let turn = &mut self.io.turn;
            match op {
                CLAIM => return i32::from(prime_lease::claim(1_000_000, &mut turn.generation)),
                START => return i32::from(prime_lease::start(turn.generation, 3_000_000)),
                OWNED => return i32::from(prime_lease::current(turn.generation)),
                RELEASE => return i32::from(prime_lease::release(turn.generation)),
                _ => {}
            }
        }
        match op {
            #[cfg(any(target_arch = "xtensa", feature = "record-host", feature = "pump-host"))]
            STARTUP_GATE | SWITCH_GATE => {
                return i32::from(super::state::Access::prime_safe(op == STARTUP_GATE, || {
                    self.now()
                }));
            }
            #[cfg(any(target_arch = "xtensa", feature = "record-host", feature = "pump-host"))]
            TARGET | ACK | FAILED | TAKE | CURRENT | ISSUE | COMMITTED | FINISH | CANCELLED
            | AVAILABLE | STARTUP => {
                return super::state::Access::receipt(op, &mut self.io.turn);
            }
            #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
            _ => {
                let timeout = match op {
                    CLAIM => 1_000_000,
                    START => 3_000_000,
                    _ => 0,
                };
                driver::scripted(op, &mut self.io.turn, timeout)
            }
            #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
            _ => 0,
        }
    }

    fn publish(&self) {
        readings::link(&self.io.link);
    }

    fn sample(&mut self) {
        let now = self.now();
        let available = self.i2c();
        let io = match &self.port {
            Port::Ready(_, _, adc) => adc.as_ref(),
            _ => None,
        };
        let b = &mut self.io;
        let emitted = b
            .pressure
            .observe(io, available, now, &mut b.event, &mut b.status);
        readings::sample(&b.status, emitted.then_some(&b.event));
    }

    fn i2c(&self) -> bool {
        matches!(self.port, Port::Ready(..))
    }
    fn ready(&self) -> bool {
        self.i2c() || matches!(self.port, Port::Uart)
    }
    fn begin(&mut self, mode: u8) -> bool {
        if mode == I2C {
            return self.open();
        }
        if matches!(self.port, Port::Uart) {
            return true;
        }
        if mode != UART || !self.close() || driver::uart(INSTALL, 0) == 0 {
            return false;
        }
        self.port = Port::Installed;
        if driver::uart(ROUTE, 0) == 0 {
            self.close();
            return false;
        }
        self.port = Port::Uart;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lost_acks_back_off_without_wrapping_the_clock() {
        let mut retry = Retry::default();
        for delay in [10_000, 20_000, 40_000, 80_000, 160_000, 320_000, 640_000] {
            let at = retry.next;
            retry.failed(at);
            assert_eq!(retry.next - at, delay);
        }
        retry.failed(u64::MAX - 1);
        assert_eq!(retry.next, u64::MAX);
        for _ in 0..300 {
            retry.failed(1);
        }
        assert_eq!(retry.next, u64::MAX);
    }
}
