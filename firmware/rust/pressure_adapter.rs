//! A synchronous loan from the ready Port A ADC. Neither operation
//! retains the output buffer. The host supplies the same two operations.
use core::{ffi::c_void, marker::PhantomData, ptr::NonNull};

#[repr(C)]
pub(crate) struct Io<'a> {
    context: *mut c_void,
    start: Option<unsafe extern "C" fn(*mut c_void) -> i32>,
    read: Option<unsafe extern "C" fn(*mut c_void, *mut u8) -> i32>,
    loan: PhantomData<&'a mut c_void>,
}

impl<'a> Io<'a> {
    // SAFETY: the live device matches these synchronous SDK operations.
    pub(crate) unsafe fn borrow(
        handle: &'a mut NonNull<c_void>,
        start: unsafe extern "C" fn(*mut c_void) -> i32,
        read: unsafe extern "C" fn(*mut c_void, *mut u8) -> i32,
    ) -> Self {
        Self {
            context: handle.as_ptr(),
            start: Some(start),
            read: Some(read),
            loan: PhantomData,
        }
    }
    #[inline(always)]
    pub(crate) fn start(&self) -> Option<i32> {
        self.start.map(|f| unsafe { f(self.context) })
    }
    #[inline(always)]
    pub(crate) fn read(&self, out: &mut [u8; 3]) -> Option<i32> {
        self.read
            .map(|f| unsafe { f(self.context, out.as_mut_ptr()) })
    }
}

#[cfg(not(target_arch = "xtensa"))]
mod host {
    use super::Io;
    use crate::pressure::{Acquisition, Event, Status, conversion};
    use core::mem::MaybeUninit;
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
    pub extern "C" fn coffee_pressure_acquisition_init(
        state: Option<&mut MaybeUninit<Acquisition>>,
    ) {
        if let Some(state) = state {
            state.write(Acquisition::new());
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn coffee_pressure_acquisition_next_wakeup_us(
        state: Option<&Acquisition>,
    ) -> u64 {
        state.map_or(0, Acquisition::wakeup)
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn coffee_pressure_acquisition_step(
        state: Option<&mut Acquisition>,
        io: Option<&Io<'_>>,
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
}
