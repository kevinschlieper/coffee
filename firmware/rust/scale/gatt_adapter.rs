//! The firmware links the five GATT drivers directly. The host can replace
//! individual submissions, without changing negotiation or link handling.
#[cfg(target_arch = "xtensa")]
unsafe extern "C" {
    safe fn gatt_exchange_mtu(conn: u16, generation: u32) -> i32;
    safe fn gatt_discover_service(conn: u16, generation: u32, uuid: u16) -> i32;
    safe fn gatt_discover_characteristics(conn: u16, generation: u32, first: u16, last: u16)
    -> i32;
    safe fn gatt_discover_descriptors(
        conn: u16,
        generation: u32,
        first: u16,
        last: u16,
        id: u32,
    ) -> i32;
    // NimBLE copies the two bytes into an mbuf before returning.
    safe fn gatt_write_cccd(
        conn: u16,
        generation: u32,
        descriptor: u16,
        id: u32,
        value: &[u8; 2],
    ) -> i32;
}

#[cfg(target_arch = "xtensa")]
pub(super) struct Ops {
    pub(super) invalid_state: i32,
}

#[cfg(not(target_arch = "xtensa"))]
use crate::Context;
#[cfg(not(target_arch = "xtensa"))]
#[repr(C)]
pub struct Ops {
    ctx: Context,
    exchange: Option<extern "C" fn(Context, u16, u32) -> i32>,
    discover: Option<extern "C" fn(Context, u16, u32, u16) -> i32>,
    chars: Option<extern "C" fn(Context, u16, u32, u16, u16) -> i32>,
    descriptors: Option<extern "C" fn(Context, u16, u32, u16, u16, u32) -> i32>,
    write: Option<extern "C" fn(Context, u16, u32, u16, u32, &[u8; 2]) -> i32>,
    pub(super) invalid_state: i32,
    pub(super) clock_us: Option<extern "C" fn() -> u64>,
}

impl Ops {
    pub(super) fn exchange(&self, conn: u16, generation: u32) -> i32 {
        #[cfg(target_arch = "xtensa")]
        return gatt_exchange_mtu(conn, generation);
        #[cfg(not(target_arch = "xtensa"))]
        self.exchange.map_or(-1, |f| f(self.ctx, conn, generation))
    }

    pub(super) fn discover(&self, conn: u16, generation: u32, uuid: u16) -> i32 {
        #[cfg(target_arch = "xtensa")]
        return gatt_discover_service(conn, generation, uuid);
        #[cfg(not(target_arch = "xtensa"))]
        self.discover
            .map_or(-1, |f| f(self.ctx, conn, generation, uuid))
    }

    pub(super) fn characteristics(&self, conn: u16, generation: u32, first: u16, last: u16) -> i32 {
        #[cfg(target_arch = "xtensa")]
        return gatt_discover_characteristics(conn, generation, first, last);
        #[cfg(not(target_arch = "xtensa"))]
        self.chars
            .map_or(-1, |f| f(self.ctx, conn, generation, first, last))
    }

    pub(super) fn descriptors(
        &self,
        conn: u16,
        generation: u32,
        first: u16,
        last: u16,
        id: u32,
    ) -> i32 {
        #[cfg(target_arch = "xtensa")]
        return gatt_discover_descriptors(conn, generation, first, last, id);
        #[cfg(not(target_arch = "xtensa"))]
        self.descriptors
            .map_or(-1, |f| f(self.ctx, conn, generation, first, last, id))
    }

    pub(super) fn subscribe(
        &self,
        conn: u16,
        generation: u32,
        handle: u16,
        id: u32,
        value: &[u8; 2],
    ) -> i32 {
        #[cfg(target_arch = "xtensa")]
        return gatt_write_cccd(conn, generation, handle, id, value);
        #[cfg(not(target_arch = "xtensa"))]
        self.write
            .map_or(-1, |f| f(self.ctx, conn, generation, handle, id, value))
    }
}
