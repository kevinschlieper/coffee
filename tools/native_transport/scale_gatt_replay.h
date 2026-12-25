// Exercise the actual SDK adapter, including its choice between a
// connection generation and a diagnostic request ID as callback data.
typedef void ble_gatt_dsc_fn(void);
static void setup_mtu_callback(void) {}
static void service_discovery_callback(void) {}
static void characteristic_discovery_callback(void) {}
static void descriptor_discovery_callback(void) {}
static void diagnostic_command_descriptor_callback(void) {}
static void diagnostic_command_write_callback(void) {}
static void write_complete_callback(void) {}
typedef struct { uint8_t type; } ble_uuid_t;
typedef struct { ble_uuid_t u; uint16_t value; } ble_uuid16_t;
#define BLE_UUID16_INIT(uuid) { {16}, (uuid) }

static int ble_gattc_exchange_mtu(uint16_t conn, ble_gatt_dsc_fn *callback, void *arg) {
    assert(!owner_mux && conn == 8 && (uintptr_t)arg == 42 && stages++ == 0);
    assert(callback == setup_mtu_callback);
    return scenario == PEER || scenario == EXPIRED ? ALREADY : 0;
}
static int ble_gattc_disc_svc_by_uuid(uint16_t conn, const ble_uuid_t *uuid,
                                      ble_gatt_dsc_fn *callback, void *arg) {
    assert(conn == 8 && (uintptr_t)arg == 42 && callback == service_discovery_callback);
    assert(uuid->type == 16 && ((const ble_uuid16_t *)uuid)->value == 0x0ffe);
    assert(stages == (scenario != EARLY));
    assert(!owner_mux && scale_view().status.stage == COFFEE_SCALE_STAGE_SERVICE_DISCOVERY);
    stages = 2;
    return scenario == FAILED ? BROKEN : 0;
}
static int ble_gattc_disc_all_chrs(uint16_t conn, uint16_t start, uint16_t end,
                                   ble_gatt_dsc_fn *callback, void *arg) {
    assert(conn == 8 && (uintptr_t)arg == 42 && stages++ == 2);
    assert(callback == characteristic_discovery_callback);
    assert(!owner_mux && scale_view().status.stage == COFFEE_SCALE_STAGE_CHARACTERISTIC_DISCOVERY);
    assert(start == 6 && end == 24);
    return 0;
}
static int ble_gattc_disc_all_dscs(uint16_t conn, uint16_t start, uint16_t end,
                                   ble_gatt_dsc_fn *callback, void *arg) {
    assert(!owner_mux && conn == 8);
    if (callback == diagnostic_command_descriptor_callback) {
        assert((uintptr_t)arg == 1 && start == 16 && end == 24 && stages++ == 5);
    } else {
        assert(callback == descriptor_discovery_callback && (uintptr_t)arg == 42);
        assert(scale_view().status.stage == COFFEE_SCALE_STAGE_CCCD_DISCOVERY);
        assert(start == 9 && end == 14 && stages++ == 3);
    }
    return 0;
}
static int ble_gattc_write_flat(uint16_t conn, uint16_t handle, const uint8_t *value,
                                uint16_t len, ble_gatt_dsc_fn *callback, void *arg) {
    assert(!owner_mux && conn == 8 && len == 2 && value[0] == 1 && value[1] == 0);
    if (callback == diagnostic_command_write_callback) {
        assert((uintptr_t)arg == 1 && handle == 17 && stages++ == 6);
    } else {
        assert(callback == write_complete_callback && (uintptr_t)arg == 42);
        assert(scale_view().status.state == COFFEE_SCALE_SUBSCRIBING);
        assert(handle == 10 && stages++ == 4);
    }
    return 0;
}
#include "coffee_ble_gatt_setup.inc.h"

static int exchange(void *ctx, uint16_t conn, uint32_t generation) {
    assert(!ctx);
    return gatt_exchange_mtu(conn, generation);
}
static int discover(void *ctx, uint16_t conn, uint32_t generation, uint16_t uuid) {
    assert(!ctx);
    return gatt_discover_service(conn, generation, uuid);
}
static int characteristics(void *ctx, uint16_t conn, uint32_t generation,
                           uint16_t start, uint16_t end) {
    assert(!ctx);
    return gatt_discover_characteristics(conn, generation, start, end);
}
static int descriptors(void *ctx, uint16_t conn, uint32_t generation,
                       uint16_t start, uint16_t end, uint32_t id) {
    assert(!ctx);
    return gatt_discover_descriptors(conn, generation, start, end, id);
}
static int subscribe(void *ctx, uint16_t conn, uint32_t generation,
                     uint16_t handle, uint32_t id, const uint8_t value[2]) {
    assert(!ctx);
    return gatt_write_cccd(conn, generation, handle, id, value);
}
