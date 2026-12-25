// Unix MicroPython fixture. Import the same functions as coffee_uart
// and replace only the clock, locks, wake signal and radio event queue.
#include "py/runtime.h"
#include "builtin_protocol.h"
#include "bookoo_scale.h"
#include <stdlib.h>

typedef struct { uint8_t type, val[6]; } ble_addr_t;
#include "bookoo_scale_discovery.h"

static void dict_store_dynamic_key(mp_obj_t dict, const char *key, mp_obj_t value) {
    mp_obj_dict_store(dict, mp_obj_new_str(key, strlen(key)), value);
}
static void dict_store(mp_obj_t dict, qstr key, mp_obj_t value) {
    mp_obj_dict_store(dict, MP_OBJ_NEW_QSTR(key), value);
}
#include "coffee_vm_identity.h"
static mp_obj_t identity(mp_obj_t kind, mp_obj_t value) {
    char field[65];
    if (kind == mp_const_none) coffee_uart_copy_ota_id(value, field);
    else copy_text_arg(field, sizeof(field), value, kind == mp_const_true);
    return mp_obj_new_bytes((const uint8_t *)field, sizeof(field));
}
static MP_DEFINE_CONST_FUN_OBJ_2(identity_obj, identity);
#include "coffee_uart_protocol_api.inc.h"
#include "coffee_ble_configure.inc.h"

static bool radio, slot;
void coffee_scale_lifecycle_enter(void) {
    if (radio || slot) abort();
    radio = true;
}
void coffee_scale_leave(void) {
    if (!radio) abort();
    radio = false;
}
void coffee_slot_lock(bool enter) {
    if (radio || slot == enter) abort();
    slot = enter;
}
uint64_t coffee_scale_received_us(void) { return 1000; }
uint8_t coffee_wake_phase(void) { return 0; }
void coffee_wake_give(void *signal) { (void)signal; abort(); }

static uint8_t peer[7];
bool coffee_sensor_send_scale(const coffee_shot_scale_event_t *event, uint32_t *depth) {
    if (radio || slot || event->reason != COFFEE_SHOT_SCALE_REASON_DEVICE_SELECTION) abort();
    peer[0] = event->address_type;
    memcpy(peer + 1, event->address, sizeof(event->address));
    *depth = 1;
    return true;
}
static mp_obj_t observed_peer(void) { return mp_obj_new_bytes(peer, sizeof(peer)); }
static MP_DEFINE_CONST_FUN_OBJ_0(observed_peer_obj, observed_peer);

static const mp_rom_map_elem_t functions[] = {
    { MP_ROM_QSTR(MP_QSTR___name__), MP_ROM_QSTR(MP_QSTR_coffee_vm_test) },
    { MP_ROM_QSTR(MP_QSTR_identity), MP_ROM_PTR(&identity_obj) },
    { MP_ROM_QSTR(MP_QSTR_make), MP_ROM_PTR(&coffee_uart_protocol_make_frame_obj) },
    { MP_ROM_QSTR(MP_QSTR_validate), MP_ROM_PTR(&coffee_uart_protocol_validate_frame_obj) },
    { MP_ROM_QSTR(MP_QSTR_decode), MP_ROM_PTR(&coffee_uart_protocol_decode_frame_obj) },
    { MP_ROM_QSTR(MP_QSTR_signal), MP_ROM_PTR(&coffee_uart_protocol_decode_signal_obj) },
    { MP_ROM_QSTR(MP_QSTR_encode), MP_ROM_PTR(&coffee_uart_protocol_encode_signal_obj) },
    { MP_ROM_QSTR(MP_QSTR_repair), MP_ROM_PTR(&coffee_uart_protocol_repair_frame_obj) },
    { MP_ROM_QSTR(MP_QSTR_configure), MP_ROM_PTR(&coffee_ble_configure_obj) },
    { MP_ROM_QSTR(MP_QSTR_observed_peer), MP_ROM_PTR(&observed_peer_obj) },
};
static MP_DEFINE_CONST_DICT(globals_table, functions);
const mp_obj_module_t coffee_vm_test = {
    .base = {&mp_type_module},
    .globals = (mp_obj_dict_t *)&globals_table,
};
MP_REGISTER_MODULE(MP_QSTR_coffee_vm_test, coffee_vm_test);
