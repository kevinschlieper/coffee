// Platform substitutions shared by the two Rust manager replays.
#include "bookoo_scale_lifecycle.h"
#include "data_plane.h"
#include "shot_store.h"
static int owner_mux, pipeline_mux;
#include "scale_session.h"
static unsigned manager_signals;
void *coffee_scale_current_manager(void) { return &manager_signals; }
void coffee_scale_signal_manager(void *task) {
    assert(task == &manager_signals);
    assert(!owner_mux && !pipeline_mux);
    ++manager_signals;
}
static bool sensor_lock;
void coffee_slot_lock(bool enter) {
    assert(!owner_mux && !pipeline_mux && sensor_lock != enter);
    sensor_lock = enter;
}
static unsigned signals;
#define BLE_HS_ETIMEOUT 13
#define portENTER_CRITICAL(lock) do { assert(!*(lock)); *(lock) = 1; } while (0)
#define portEXIT_CRITICAL(lock) do { assert(*(lock)); *(lock) = 0; } while (0)
#include "coffee_ble_publication.inc.h"
void coffee_scale_heap(uint8_t kind, coffee_radio_heap_t *out) {
    assert(!owner_mux && kind <= 2);
    *out = (coffee_radio_heap_t){ 65536 + kind, 32768 + kind };
}
uint8_t coffee_wake_phase(void) { assert(!owner_mux); return COFFEE_SHOT_LIVE_MACHINE; }
void *coffee_wake_create(void) { assert(!owner_mux); return &signals; }
void coffee_wake_give(void *handle) {
    assert(!owner_mux && !sensor_lock && handle == &signals);
    ++signals;
}
void coffee_wake_take(void *handle, int32_t timeout) {
    (void)timeout;
    assert(!owner_mux && handle == &signals);
}
