//! app_main enters at most once. All file and partition operations
//! borrow memory synchronously. An unfinished OTA writer aborts on drop.
use super::{
    record::Record,
    sd::{self, Block, Workspace},
};
use core::{ffi::CStr, mem::MaybeUninit};

unsafe extern "C" {
    safe fn coffee_sd_directory() -> bool;
    fn coffee_sd_loaded(record: &Record);
    fn coffee_sd_failed(slot: u8, record: &Record, code: i32);
}

pub(super) fn directory() -> bool {
    coffee_sd_directory()
}
pub(super) fn initialize(
    out: &mut MaybeUninit<([Record; 2], Record)>,
) -> &mut ([Record; 2], Record) {
    // All-zero is a valid bit pattern for Record and arrays thereof.
    unsafe {
        out.as_mut_ptr().write_bytes(0, 1);
        out.assume_init_mut()
    }
}
pub(super) fn loaded(r: &Record) {
    unsafe { coffee_sd_loaded(r) }
}
pub(super) fn failed(slot: u8, record: &Record, code: i32) {
    unsafe {
        coffee_sd_failed(slot, record, code);
    }
}
// Exclusive entry from the single recovery main task. The static records,
// path and hash workspaces stay out of the flash driver's call chain.
#[cfg_attr(target_arch = "xtensa", unsafe(export_name = "coffee_recover_sd"))]
#[inline(never)]
pub(super) fn execute(
    report: &mut super::report::Report,
    work: &mut Workspace,
    block: &mut Block,
    slots: &mut MaybeUninit<([Record; 2], Record)>,
    main: &mut super::partition_adapter::Main,
) -> Result<sd::Receipt, &'static CStr> {
    sd::run(report, work, block, slots, main)
}
#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_recover_sd(
    partition: core::ptr::NonNull<core::ffi::c_void>,
    capacity: u32,
    block: &mut Block,
    error: &mut i32,
    detail: &mut *const core::ffi::c_char,
) -> i32 {
    static mut WORK: Workspace = Workspace::EMPTY;
    static mut RECORDS: MaybeUninit<([Record; 2], Record)> = MaybeUninit::uninit();
    let work = &raw mut WORK;
    let records = &raw mut RECORDS;
    let result = unsafe {
        execute(
            &mut super::report::Report::new(None),
            &mut *work,
            block,
            &mut *records,
            &mut super::partition_adapter::Main::fixture(partition, capacity),
        )
    };
    *error = 0;
    match result {
        Err(why) => {
            *detail = why.as_ptr();
            -2
        }
        Ok(receipt) => {
            *detail = receipt.detail.map_or(core::ptr::null(), CStr::as_ptr);
            if receipt.code < 0 {
                *error = -receipt.code;
                -1
            } else {
                receipt.code
            }
        }
    }
}
