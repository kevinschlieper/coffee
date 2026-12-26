//! Standalone host witness. Device code calls the ADC driver directly.
use crate::pressure::{Acquisition, Converter, Event, Status, conversion};
use core::{ffi::c_void, mem::MaybeUninit};

#[repr(C)]
pub struct Io {
    context: *mut c_void,
    start: Option<unsafe extern "C" fn(*mut c_void) -> i32>,
    read: Option<unsafe extern "C" fn(*mut c_void, *mut u8) -> i32>,
}

impl Converter for Io {
    fn start(&self) -> Option<i32> {
        self.start.map(|f| unsafe { f(self.context) })
    }
    fn read(&self, out: &mut [u8; 3]) -> Option<i32> {
        self.read
            .map(|f| unsafe { f(self.context, out.as_mut_ptr()) })
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pressure_decode_conversion(
    bytes: Option<&[u8; 3]>,
    code: Option<&mut MaybeUninit<i16>>,
    uv: Option<&mut MaybeUninit<i32>>,
    mbar: Option<&mut MaybeUninit<i32>>,
    in_range: Option<&mut MaybeUninit<bool>>,
) -> bool {
    let (Some(reading), Some(code), Some(uv), Some(mbar), Some(in_range)) =
        (bytes.and_then(|b| conversion(*b)), code, uv, mbar, in_range)
    else {
        return false;
    };
    code.write(reading.0);
    uv.write(reading.1);
    mbar.write(reading.2);
    in_range.write(reading.3);
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pressure_acquisition_init(state: Option<&mut MaybeUninit<Acquisition>>) {
    if let Some(state) = state {
        state.write(Acquisition::new());
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pressure_acquisition_next_wakeup_us(state: Option<&Acquisition>) -> u64 {
    state.map_or(0, Acquisition::wakeup)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pressure_acquisition_step(
    state: Option<&mut Acquisition>,
    io: Option<&Io>,
    bus: bool,
    now: u64,
    event: Option<&mut MaybeUninit<Event>>,
    status: Option<&mut MaybeUninit<Status>>,
) -> bool {
    let (Some(state), Some(event), Some(status)) = (state, event, status) else {
        return false;
    };
    state.observe(
        io,
        bus,
        now,
        event.write(Event::EMPTY),
        status.write(Status::EMPTY),
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pressure_status_refresh(status: Option<&mut Status>, now: u64) {
    if let Some(s) = status {
        s.refresh(now)
    }
}
