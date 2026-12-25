//! Synchronous entry points for the host's ordered rotation driver.
//! The caller holds the data-plane lock or has exclusive fixture access.
use super::*;

#[unsafe(no_mangle)]
extern "C" fn coffee_panel_power(awake: bool) {
    super::super::handoff::presented(awake);
}

#[unsafe(no_mangle)]
extern "C" fn coffee_test_take_button() -> bool {
    super::super::handoff::take_button()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_rotation_read_locked(out: &mut MaybeUninit<View>) {
    out.write(unsafe { borrowed(|input| input.rotation.snapshot()) });
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_rotation_init_locked(rotation: u8, started: bool) -> bool {
    unsafe {
        borrowed(|input| {
            input
                .rotation
                .initialize(rotation, started, super::super::panel_ready())
        })
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_rotation_open_locked(rotation: u8, width: i32, height: i32) -> bool {
    unsafe { borrowed(|input| input.rotation.opened(rotation, width, height)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_rotation_request_locked(rotation: u8, started: bool) -> Disposition {
    unsafe { borrowed(|input| input.request(rotation, started)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_rotation_poll_locked() -> Sampling {
    unsafe { borrowed(|input| input.rotation.poll()) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_rotation_begin_locked(token: &Token, touch: bool) -> bool {
    unsafe { borrowed(|input| input.rotation.begin(*token, touch)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_rotation_complete_locked(
    token: &Token,
    succeeded: bool,
    generation: &mut MaybeUninit<u32>,
) -> Disposition {
    let (result, id) = unsafe { finish_locked(*token, succeeded) };
    generation.write(id);
    result
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_touch_store_locked(event: &TouchEvent) -> bool {
    unsafe { borrowed(|input| input.store(event)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_touch_read_locked(
    available: bool,
    after: u32,
    limit: u8,
    out: Option<&mut MaybeUninit<TouchBatch>>,
) -> bool {
    unsafe { borrowed(|input| read(input, available, after, limit, out)) }
}
