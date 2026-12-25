//! Only the native parity witnesses construct a C GATT object. The
//! firmware manager has exclusive access and calls Gatt methods directly.
use super::{
    gatt::{Evidence, Gatt, STALE, notification_route},
    gatt_adapter::Ops,
};
use core::mem::MaybeUninit;

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_notification_route(
    ready: bool,
    connection: u16,
    notify: u16,
    incoming: u16,
    attribute: u16,
    has_mbuf: bool,
) -> u32 {
    notification_route(ready, connection, notify, incoming, attribute, has_mbuf)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_gatt_init(out: Option<&mut MaybeUninit<Gatt>>) {
    if let Some(out) = out {
        out.write(Gatt::default());
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_gatt_mtu_evidence_reset(out: Option<&mut MaybeUninit<Evidence>>) {
    if let Some(out) = out {
        out.write(Evidence::EMPTY);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_gatt_mtu_evidence_record(
    e: Option<&mut Evidence>,
    conn: u16,
    generation: u32,
    current: u32,
    cid: u16,
    att: u16,
    status: i32,
    mtu: u16,
    minimum: u16,
    observed: u64,
) -> bool {
    if generation != current || status != 0 || mtu < minimum || cid != att {
        return false;
    }
    e.is_some_and(|e| e.record(conn, generation, cid, mtu, observed))
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_gatt_mtu_evidence_matches(
    e: Option<&Evidence>,
    conn: u16,
    generation: u32,
    att: u16,
    minimum: u16,
) -> bool {
    e.is_some_and(|e| e.matches(conn, generation, att, minimum))
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_gatt_notification_route(
    g: Option<&Gatt>,
    conn: u16,
    attribute: u16,
    has_mbuf: bool,
) -> u32 {
    g.map_or(1, |g| g.route(conn, attribute, has_mbuf))
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_gatt_notification_matches(
    g: Option<&Gatt>,
    conn: u16,
    attribute: u16,
) -> bool {
    coffee_scale_gatt_notification_route(g, conn, attribute, true) == 0
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_gatt_setup_begin(
    g: Option<&mut Gatt>,
    conn: u16,
    generation: u32,
    now: u64,
    timeout: u64,
    ops: Option<&Ops>,
) -> i32 {
    let (Some(g), Some(ops)) = (g, ops) else {
        return -1;
    };
    g.exchange(conn, generation, now, timeout, None, ops)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_gatt_setup_begin_wait_peer_mtu(
    g: Option<&mut Gatt>,
    conn: u16,
    generation: u32,
    now: u64,
    timeout: u64,
    already: i32,
    ops: Option<&Ops>,
) -> i32 {
    let (Some(g), Some(ops)) = (g, ops) else {
        return -1;
    };
    g.exchange(conn, generation, now, timeout, Some(already), ops)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_gatt_setup_mtu_result(
    g: Option<&mut Gatt>,
    conn: u16,
    generation: u32,
    at: u64,
    status: i32,
    mtu: u16,
    minimum: u16,
    invalid: i32,
    timeout: i32,
    ops: Option<&Ops>,
) -> u32 {
    let Some(g) = g else {
        return STALE;
    };
    g.mtu_result(
        conn, generation, at, status, mtu, minimum, invalid, timeout, ops,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_gatt_setup_peer_mtu_result(
    g: Option<&mut Gatt>,
    conn: u16,
    generation: u32,
    e: Option<&Evidence>,
    att: u16,
    minimum: u16,
    invalid: i32,
    timeout: i32,
    ops: Option<&Ops>,
) -> u32 {
    let (Some(g), Some(e)) = (g, e) else {
        return STALE;
    };
    g.peer_mtu(conn, generation, e, att, minimum, invalid, timeout, ops)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_gatt_setup_begin_peer_mtu(
    g: Option<&mut Gatt>,
    conn: u16,
    generation: u32,
    now: u64,
    wait: u64,
    e: Option<&Evidence>,
    att: u16,
    minimum: u16,
    invalid: i32,
    timeout: i32,
    ops: Option<&Ops>,
) -> i32 {
    let (Some(g), Some(e), Some(ops)) = (g, e, ops) else {
        return -1;
    };
    g.begin_peer(
        conn, generation, now, wait, e, att, minimum, invalid, timeout, ops,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_gatt_setup_expire(
    g: Option<&mut Gatt>,
    now: u64,
    error: i32,
) -> bool {
    let Some(g) = g else {
        return false;
    };
    g.expire(now, error)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_gatt_service_event(
    g: Option<&mut Gatt>,
    status: i32,
    done: i32,
    uuid: u16,
    start: u16,
    end: u16,
    ops: Option<&Ops>,
) -> i32 {
    let (Some(g), Some(ops)) = (g, ops) else {
        return -1;
    };
    g.service(status, done, uuid, start, end, ops)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_gatt_characteristic_event(
    g: Option<&mut Gatt>,
    status: i32,
    done: i32,
    uuid: u16,
    definition: u16,
    value: u16,
    props: u16,
    notify: u16,
    write: u16,
    ops: Option<&Ops>,
) -> i32 {
    let (Some(g), Some(ops)) = (g, ops) else {
        return -1;
    };
    g.characteristic(
        status, done, uuid, definition, value, props, notify, write, ops,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_gatt_descriptor_event(
    g: Option<&mut Gatt>,
    status: i32,
    done: i32,
    source: u16,
    uuid: u16,
    handle: u16,
    ops: Option<&Ops>,
) -> i32 {
    let (Some(g), Some(ops)) = (g, ops) else {
        return -1;
    };
    g.descriptor(status, done, source, uuid, handle, ops)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_gatt_subscription_result(g: Option<&mut Gatt>, status: i32) -> bool {
    let Some(g) = g else {
        return false;
    };
    g.subscribed(status)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_gatt_command_probe_begin(
    g: Option<&mut Gatt>,
    id: u32,
    ops: Option<&Ops>,
) -> i32 {
    let (Some(g), Some(ops)) = (g, ops) else {
        return -1;
    };
    g.probe(id, ops)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_gatt_command_probe_descriptor_event(
    g: Option<&mut Gatt>,
    status: i32,
    done: i32,
    source: u16,
    uuid: u16,
    handle: u16,
    id: u32,
    ops: Option<&Ops>,
) -> i32 {
    let (Some(g), Some(ops)) = (g, ops) else {
        return -1;
    };
    g.probe_descriptor(status, done, source, uuid, handle, id, ops)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_scale_gatt_command_probe_subscription_result(
    g: Option<&mut Gatt>,
    id: u32,
    status: i32,
) -> bool {
    let Some(g) = g else {
        return false;
    };
    g.probe_subscribed(id, status)
}
