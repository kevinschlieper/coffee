// Unix MicroPython fixture. Import the same functions as coffee_uart
// and substitute the synchronous platform operations on the Unix port.
#define COFFEE_VM_BINDINGS 1
#include "py/runtime.h"
#include "py/objint.h"
#include "py/objlist.h"
#include "py/objtuple.h"
#include "py/objstr.h"
#include "py/mpthread.h"
#include "ready_graph.h"
#include "display_ui_contract.h"
#include "coffee_vm_handoff.inc.h"
#include "coffee_uart_layout.inc.h"
#include "builtin_protocol.h"
#include "bookoo_scale.h"
#include <stdlib.h>

#include <stdio.h>
#define VM_FAILURE() fixture_failed(__func__, __LINE__)
static _Noreturn void fixture_failed(const char *function, int line) {
    fprintf(stderr, "Unexpected VM handoff in %s at embedded_bindings.c line %d\n",
            function, line);
    abort();
}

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

static mp_obj_t shot_text(mp_obj_t obj) {
    char field[33];
    shot_copy_text(field, sizeof(field), obj);
    return mp_obj_new_str(field, strlen(field));
}
static MP_DEFINE_CONST_FUN_OBJ_1(shot_text_obj, shot_text);

static mp_obj_t notes(mp_obj_t obj) {
    char field[385];
    copy_review_notes(field, sizeof(field), obj);
    return mp_obj_new_str(field, strlen(field));
}
static MP_DEFINE_CONST_FUN_OBJ_1(notes_obj, notes);

static mp_obj_t capture(mp_obj_t obj) {
    char field[33];
    copy_display_capture_id(field, sizeof(field), obj);
    return mp_obj_new_str(field, strlen(field));
}
static MP_DEFINE_CONST_FUN_OBJ_1(capture_obj, capture);

static mp_obj_t timestamp(mp_obj_t obj) {
    return mp_obj_new_int_from_ll(shot_statistics_timestamp(obj));
}
static MP_DEFINE_CONST_FUN_OBJ_1(timestamp_obj, timestamp);

#include "coffee_uart_protocol_api.inc.h"
#include "coffee_ble_configure.inc.h"

#include "control_requests.h"
#include "client_commands.h"
#include "lib/crypto-algorithms/sha256.h"

// Let the real binding choose between external and internal RAM. Keep
// both native heaps separate from the interpreter heap that boxes results.
#include "data_plane.h"
enum { MALLOC_CAP_SPIRAM = 1, MALLOC_CAP_INTERNAL = 2, MALLOC_CAP_8BIT = 4 };
static void *scratch;
static unsigned unavailable, attempted;
static void *heap_caps_calloc(size_t count, size_t bytes, unsigned caps) {
    if (scratch || coffee_test_vm_pending()) VM_FAILURE();
    unsigned region = caps & ~MALLOC_CAP_8BIT;
    if (!(caps & MALLOC_CAP_8BIT) ||
        (region != MALLOC_CAP_SPIRAM && region != MALLOC_CAP_INTERNAL)) VM_FAILURE();
    attempted |= region;
    if (region & unavailable) return NULL;
    scratch = calloc(count, bytes);
    if (!scratch) VM_FAILURE();
    return scratch;
}
static mp_obj_t scratch_faults(mp_obj_t mask) {
    if (scratch || coffee_test_vm_pending()) VM_FAILURE();
    unsigned prior = attempted;
    attempted = 0;
    unavailable = mp_obj_get_int(mask);
    return mp_obj_new_int(prior);
}
static MP_DEFINE_CONST_FUN_OBJ_1(scratch_faults_obj, scratch_faults);
static void heap_caps_free(void *block) {
    if (!scratch || block != scratch) VM_FAILURE();
    free(block);
    scratch = NULL;
}
#include "coffee_uart_target_logs.inc.h"
// The device registers this sibling from the same include. There is
// no history queue in this VM fixture.
static __attribute__((unused)) MP_DEFINE_CONST_FUN_OBJ_1(
    coffee_uart_resource_history_submit_obj, coffee_uart_resource_history_submit);
#include "coffee_uart_control_binding.inc.h"

// No workers in this fixture. Install native storage and admit the
// session through the Rust owner. The machine replay covers live startup.
static coffee_control_core_t core;
static bool state_lock, control_lock, tx_lock[2];
extern void coffee_test_tx_install(void *, void *);
uint64_t coffee_brew_tick(void) { return 9000; }
static mp_obj_t admit_control(void) {
    static const char id[64] = "guest", runtime[65] = "unix";
    static const char profile[65] = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    bool wake = false;
    coffee_test_control_install(&core, &control_lock);
    coffee_test_tx_install(tx_lock, tx_lock + 1);
    return mp_obj_new_bool(coffee_control_admit(&core, coffee_test_control_ledger(&core),
        id, runtime, profile, 1, coffee_brew_tick(), 1000, false, &wake));
}
static MP_DEFINE_CONST_FUN_OBJ_0(admit_control_obj, admit_control);

// Take the actual queued bytes only after the guest has overwritten
// and released its source, then complete the transfer at the boundary.
static mp_obj_t take_injection(void) {
    coffee_control_event_t event;
    if (scratch || state_lock || control_lock || tx_lock[0] || tx_lock[1] ||
        coffee_test_vm_pending()) VM_FAILURE();
    if (!coffee_control_take_injection(&core, COFFEE_DIR_LCC_TO_GICAR,
                                       42, coffee_brew_tick(), &event)) return mp_const_none;
    coffee_control_finish_injection(&core, COFFEE_DIR_LCC_TO_GICAR,
                                    event.request_id, event.output_length, true, false);
    return mp_obj_new_bytes(event.output, event.output_length);
}
static MP_DEFINE_CONST_FUN_OBJ_0(take_injection_obj, take_injection);

static bool mail_lock;
void coffee_mail_enter(void) {
    if (mail_lock || state_lock || control_lock) VM_FAILURE();
    mail_lock = true;
}
void coffee_mail_leave(void) {
    if (!mail_lock) VM_FAILURE();
    mail_lock = false;
}
void coffee_uart_lock_state(bool enter) {
    if (state_lock == enter) VM_FAILURE();
    state_lock = enter;
}
bool coffee_signal_take(void *mutex) {
    if (mutex != &control_lock || control_lock || state_lock) VM_FAILURE();
    control_lock = true;
    return true;
}
void coffee_signal_give(void *mutex) {
    if (mutex != &control_lock || !control_lock || state_lock) VM_FAILURE();
    control_lock = false;
}
uint32_t coffee_uart_ticks(uint32_t ms) { return ms; }
bool coffee_control_transmit(void *mutex, bool acquire, uint32_t ticks) {
    (void)ticks;
    if ((mutex != tx_lock && mutex != tx_lock + 1) || control_lock || state_lock ||
        *(bool *)mutex == acquire || coffee_test_vm_pending() != 1) VM_FAILURE();
    *(bool *)mutex = acquire;
    return true;
}
void coffee_control_wait_tick(void) { VM_FAILURE(); }
void coffee_data_plane_pump_strength_startup_notify(void) {}
bool coffee_data_plane_pump_strength_auto_stop_admit(
        const char *id, uint32_t owner, uint32_t run, uint32_t epoch, uint64_t now) {
    (void)id; (void)owner; (void)run; (void)epoch; (void)now;
    VM_FAILURE();
}

// Use the pinned Unix port's own hashlib driver. No VM objects may
// survive into the waiting part of a publish or service operation.
bool coffee_control_hash(const uint8_t prefix[9], const uint8_t *meta, size_t m,
                         const uint8_t *data, size_t n, uint8_t out[32]) {
    // Close hashes an empty native request after releasing the GIL.
    if ((n && coffee_test_vm_pending()) || control_lock || state_lock) VM_FAILURE();
    CRYAL_SHA256_CTX hash;
    sha256_init(&hash);
    sha256_update(&hash, prefix, 9);
    if (m) sha256_update(&hash, meta, m);
    if (n) sha256_update(&hash, data, n);
    sha256_final(&hash, out);
    return true;
}

static bool radio, slot;
void coffee_scale_lifecycle_enter(void) {
    if (radio || slot) VM_FAILURE();
    radio = true;
}
void coffee_scale_leave(void) {
    if (!radio) VM_FAILURE();
    radio = false;
}
void coffee_slot_lock(bool enter) {
    if (radio || slot == enter) VM_FAILURE();
    slot = enter;
}
uint64_t coffee_scale_received_us(void) { return 1000; }
uint8_t coffee_wake_phase(void) { return 0; }
void coffee_wake_give(void *signal) { (void)signal; VM_FAILURE(); }

static uint8_t peer[7];
bool coffee_sensor_send_scale(const coffee_shot_scale_event_t *event, uint32_t *depth) {
    if (radio || slot || event->reason != COFFEE_SHOT_SCALE_REASON_DEVICE_SELECTION) VM_FAILURE();
    peer[0] = event->address_type;
    memcpy(peer + 1, event->address, sizeof(event->address));
    *depth = 1;
    return true;
}
static mp_obj_t observed_peer(void) { return mp_obj_new_bytes(peer, sizeof(peer)); }
static MP_DEFINE_CONST_FUN_OBJ_0(observed_peer_obj, observed_peer);

// Only the platform mutex, clock and PSRAM allocator are substituted.
// The parser and publication guard are the firmware owners.
static bool display_lock;
void *coffee_layout_allocate(size_t size) { return calloc(1, size); }
bool coffee_layout_lock(void *mutex, bool wait) {
    if (mutex != &display_lock || display_lock || slot || radio) VM_FAILURE();
    if (coffee_test_vm_pending() != (uint32_t)wait) VM_FAILURE();
    display_lock = true;
    return true;
}
void coffee_layout_unlock(void *mutex) {
    if (mutex != &display_lock || !display_lock || slot || radio) VM_FAILURE();
    display_lock = false;
}
uint64_t coffee_slot_clock(void) { return 10000; }
static mp_obj_t open_panel(void) {
    coffee_test_install_ui(&display_lock);
    return mp_obj_new_bool(coffee_layout_open());
}
static MP_DEFINE_CONST_FUN_OBJ_0(open_panel_obj, open_panel);

static mp_obj_t panel_text(void) {
    static coffee_display_layout_t snapshot;
    if (coffee_test_vm_pending() || display_lock) VM_FAILURE();
    if (!coffee_layout_snapshot(&snapshot) || snapshot.count != 4 ||
        snapshot.commands[2].opcode != COFFEE_DISPLAY_UI_TEXT) return mp_const_none;
    const char *text = snapshot.commands[2].payload.text;
    return mp_obj_new_str(text, strlen(text));
}
static MP_DEFINE_CONST_FUN_OBJ_0(panel_text_obj, panel_text);

static const mp_rom_map_elem_t functions[] = {
    { MP_ROM_QSTR(MP_QSTR___name__), MP_ROM_QSTR(MP_QSTR_coffee_vm_test) },
    { MP_ROM_QSTR(MP_QSTR_open_panel), MP_ROM_PTR(&open_panel_obj) },
    { MP_ROM_QSTR(MP_QSTR_ui_validate), MP_ROM_PTR(&coffee_uart_display_ui_validate_obj) },
    { MP_ROM_QSTR(MP_QSTR_ui_publish), MP_ROM_PTR(&coffee_uart_display_ui_publish_obj) },
    { MP_ROM_QSTR(MP_QSTR_panel_text), MP_ROM_PTR(&panel_text_obj) },
    { MP_ROM_QSTR(MP_QSTR_ready_graph), MP_ROM_PTR(&coffee_uart_display_ready_graph_obj) },
    { MP_ROM_QSTR(MP_QSTR_shot_text), MP_ROM_PTR(&shot_text_obj) },
    { MP_ROM_QSTR(MP_QSTR_notes), MP_ROM_PTR(&notes_obj) },
    { MP_ROM_QSTR(MP_QSTR_capture), MP_ROM_PTR(&capture_obj) },
    { MP_ROM_QSTR(MP_QSTR_timestamp), MP_ROM_PTR(&timestamp_obj) },
    { MP_ROM_QSTR(MP_QSTR_identity), MP_ROM_PTR(&identity_obj) },
    { MP_ROM_QSTR(MP_QSTR_take_injection), MP_ROM_PTR(&take_injection_obj) },
    { MP_ROM_QSTR(MP_QSTR_admit_control), MP_ROM_PTR(&admit_control_obj) },
    { MP_ROM_QSTR(MP_QSTR_control_open), MP_ROM_PTR(&coffee_uart_control_open_obj) },
    { MP_ROM_QSTR(MP_QSTR_control_publish), MP_ROM_PTR(&coffee_uart_control_publish_obj) },
    { MP_ROM_QSTR(MP_QSTR_control_service), MP_ROM_PTR(&coffee_uart_control_service_obj) },
    { MP_ROM_QSTR(MP_QSTR_control_inject), MP_ROM_PTR(&coffee_uart_control_inject_obj) },
    { MP_ROM_QSTR(MP_QSTR_control_renew), MP_ROM_PTR(&coffee_uart_control_renew_obj) },
    { MP_ROM_QSTR(MP_QSTR_control_close), MP_ROM_PTR(&coffee_uart_control_close_obj) },
    { MP_ROM_QSTR(MP_QSTR_control_status), MP_ROM_PTR(&coffee_uart_control_status_obj) },
    { MP_ROM_QSTR(MP_QSTR_control_receipt), MP_ROM_PTR(&coffee_uart_control_receipt_obj) },
    { MP_ROM_QSTR(MP_QSTR_log_files), MP_ROM_PTR(&coffee_uart_log_files_obj) },
    { MP_ROM_QSTR(MP_QSTR_scratch_faults), MP_ROM_PTR(&scratch_faults_obj) },
    { MP_ROM_QSTR(MP_QSTR_control_poll), MP_ROM_PTR(&coffee_uart_control_poll_obj) },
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
