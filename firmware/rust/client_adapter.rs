//! One UART service survives every VM. All access to its client occurs
//! inside the UART state lock. No identity borrow survives a driver call.
use crate::client::{Id, Session, session_id, workspace::Client};
use core::{cell::UnsafeCell, mem::MaybeUninit};

struct Shared(UnsafeCell<Client>);
// SAFETY: the binding holds the UART state lock, including for reads.
// The only way out of a borrow is a detached copy or a scalar result.
unsafe impl Sync for Shared {}
static STATE: Shared = Shared(UnsafeCell::new(Client::EMPTY));

unsafe fn locked<T>(op: impl FnOnce(&mut Client) -> T) -> T {
    op(unsafe { &mut *STATE.0.get() })
}

pub(super) mod workspace;

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_client_retry(booted: bool, id: &Id, expected: &Id) -> bool {
    unsafe {
        crate::transport::run_adapter::locked(|run| {
            locked(|client| {
                client.retry(booted, run.lifecycle(), workspace::profile(), id, expected)
            })
        })
    }
}

#[unsafe(no_mangle)]
extern "C" fn coffee_session_id_valid(session: &Session) -> bool {
    session_id(session).is_some()
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_client_may_open(
    session: &Session,
    profile: &Id,
    id: &Id,
    expected: &Id,
) -> bool {
    unsafe { locked(|client| client.may_open(session, profile, id, expected)) }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_client_opened(session: &Session) {
    unsafe { locked(|client| client.opened(session)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_client_running() -> bool {
    unsafe { crate::transport::run_adapter::locked(|run| locked(|client| client.running(run))) }
}

// Both queue handles have just been read under the UART state lock.
// The caller retains the lock through the command ledger reservation.
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_uart_admission_locked(port: u8, generation: &mut u32) -> u8 {
    unsafe {
        crate::transport::run_adapter::locked(|run| {
            *generation = run.generation();
            let live = locked(|client| client.running(run));
            crate::transport::submit::admission(live, run.worker(port))
        })
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_client_snapshot(out: &mut MaybeUninit<Id>) {
    out.write(unsafe { locked(|client| client.snapshot()) });
}
