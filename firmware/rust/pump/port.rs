//! One task owns both transports on the shared pins. Only commands and
//! detached readings cross the board boundary.
#![forbid(unsafe_code)]
mod dimmer;
mod startup;
mod worker;

#[cfg(any(target_arch = "xtensa", feature = "pump-host"))]
use super::state::capture_adapter as capture;
use super::{
    link::{I2C, Retry, SET_NO_ACK, UART},
    port_adapter::{self as driver, Adc, Bus, Dimmer},
    readings_adapter as readings,
    state::{
        Access,
        receipts::{Change, Readback, Target},
    },
};
#[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
use crate::control::prime_lease;
use crate::{
    pressure::{Acquisition, Event, Status},
    snapshots::{Link, PumpPower, PumpReceipt},
};
use core::mem::MaybeUninit;
#[cfg(not(any(target_arch = "xtensa", feature = "pump-host")))]
use driver::capture;
#[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
use driver::prime_lease;

include!(concat!(env!("OUT_DIR"), "/dimmer_commands.rs"));

pub(super) const TRANSMIT: u8 = TX;

type Error = &'static [u8];
type Result<T> = core::result::Result<T, Error>;
const NONE: u8 = 0;
const RETRY_US: u64 = 10_000_000;
const PREEMPTED: Error = b"interface_change_preempted";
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
    target: Target,
    readback: Readback,
    generation: u32,
    link: Link,
    last_shot: [u8; 33],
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
        target: Target::EMPTY,
        readback: Readback::default(),
        generation: 0,
        last_shot: [0; 33],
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

    fn claim(&mut self) -> bool {
        prime_lease::claim(1_000_000, &mut self.io.generation)
    }

    fn prime_safe(&self, startup: bool) -> bool {
        Access::prime_safe(startup, driver::clock)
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
