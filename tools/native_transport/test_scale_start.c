/* Exercise the actual Rust launch and RTOS queue driver with fallible
 * platform resources. A withdrawn handle must never outlive its storage. */
#include <assert.h>
#include <stdlib.h>
#include <string.h>
#include "scale_manager.h"
#include "bookoo_scale_lifecycle.h"
typedef struct { uint8_t type, val[6]; } ble_addr_t;
#define COFFEE_BLE_ATT_RX_DIAG 1
#include "scale_status.h"

#define COFFEE_BLE_CALLBACK_QUEUE_DEPTH COFFEE_RADIO_CALLBACKS
#define COFFEE_BLE_REQUEST_QUEUE_DEPTH COFFEE_RADIO_REQUESTS
#define MALLOC_CAP_SPIRAM 1
#define MALLOC_CAP_8BIT 2
#define portBYTE_ALIGNMENT 16U
typedef coffee_radio_link_t callback_event_t;
typedef coffee_radio_request_t owner_request_t;
typedef struct { bool live; } StaticQueue_t;
static StaticQueue_t callback_queue_control, request_queue_control;
#define callback_queue ((StaticQueue_t *)coffee_test_scale_queue(true))
#define request_queue ((StaticQueue_t *)coffee_test_scale_queue(false))

enum { NO_MEMORY = 257, TIMEOUT = 263, TIMER_ERROR = 265 };
enum { ALLOC_EVENTS, CREATE_EVENTS, ALLOC_REQUESTS, CREATE_REQUESTS,
       CREATE_TIMER, ARM_TIMER, LAUNCH_TIMEOUT, LAUNCH, SUCCESS };
static unsigned fault, allocations, live, timers, stops, launches, signals, records;
static uint64_t now, requested;
static int timer;
static bool owned, armed;
static const ble_addr_t peer = { 1, { 6, 5, 4, 3, 2, 1 } };

void coffee_scale_lifecycle_enter(void) { assert(!owned); owned = true; }
void coffee_scale_leave(void) { assert(owned); owned = false; }
void coffee_scale_heap(uint8_t kind, coffee_radio_heap_t *out) {
    assert(!owned && kind < 2);
    *out = (coffee_radio_heap_t){ 50000 + kind, 20000 + kind };
}
uint64_t coffee_scale_received_us(void) { assert(!owned); return now; }
void coffee_scale_signal_manager(void *task) {
    assert(task == &signals && !owned);
    ++signals;
}
static void *heap_caps_aligned_alloc(size_t alignment, size_t bytes, int caps) {
    assert(!owned && alignment == portBYTE_ALIGNMENT && caps == 3);
    assert(!callback_queue && !request_queue);
    assert(bytes == (live ? COFFEE_RADIO_REQUESTS * sizeof(owner_request_t) :
        COFFEE_RADIO_CALLBACKS * sizeof(callback_event_t)));
    ++allocations;
    now += 20;
    if (fault == (live ? ALLOC_REQUESTS : ALLOC_EVENTS)) return NULL;
    ++live;
    return malloc(bytes);
}
static void heap_caps_free(void *memory) {
    assert(!owned && !callback_queue && !request_queue && live && memory);
    --live;
    free(memory);
}
static StaticQueue_t *xQueueCreateStatic(size_t depth, size_t item_size,
                                        void *bytes, StaticQueue_t *control) {
    bool callback = control == &callback_queue_control;
    assert(!owned && bytes && !control->live && !callback_queue && !request_queue);
    assert(depth == (callback ? COFFEE_RADIO_CALLBACKS : COFFEE_RADIO_REQUESTS));
    assert(item_size == (callback ? sizeof(callback_event_t) : sizeof(owner_request_t)));
    if (fault == (callback ? CREATE_EVENTS : CREATE_REQUESTS)) return NULL;
    control->live = true;
    return control;
}
static void vQueueDelete(StaticQueue_t *control) {
    assert(!owned && !callback_queue && !request_queue && control->live);
    control->live = false;
}
#include "coffee_ble_queues.inc.h"

#define held owned
#include "scale_sensor.h"
#undef held
bool coffee_sensor_send_scale(const coffee_shot_scale_event_t *event, uint32_t *depth) {
    assert(!owned && !sensor_lock && !event->generation);
    assert(event->reason == COFFEE_SHOT_SCALE_REASON_DEVICE_SELECTION);
    assert(event->address_type == peer.type && !memcmp(event->address, peer.val, 6));
    if (callback_queue) {
        assert(request_queue && event->received_us == requested);
        ++records;
        coffee_scale_start(NO_MEMORY);  /* concurrent admission while publishing */
    } else {
        assert(!request_queue && event->received_us == 1);
    }
    *depth = records + 1;
    return true;
}
int32_t coffee_scale_timer_create(void **out) {
    assert(!owned && *out == NULL);
    if (fault == CREATE_TIMER) return TIMER_ERROR;
    assert(++timers == 1);
    *out = &timer;
    return 0;
}
int32_t coffee_scale_timer_arm(void *handle, uint64_t us) {
    assert(!owned && !armed && handle == &timer);
    assert(us == coffee_scale_startup_timeout_us() - (now - requested));
    if (fault == ARM_TIMER) return TIMER_ERROR;
    armed = true;
    return 0;
}
void coffee_scale_timer_stop(void *handle) {
    assert(!owned && handle == &timer && callback_queue && request_queue);
    ++stops;
    armed = false;
}
void *coffee_scale_launch_manager(void) {
    assert(!owned && armed && callback_queue->live && request_queue->live);
    ++launches;
    if (fault == LAUNCH_TIMEOUT) {
        now = requested + coffee_scale_startup_timeout_us();
        coffee_scale_timeout(TIMEOUT);
        // The deadline fired inside creation, before there was any
        // task to notify. No callback may borrow a failed handle.
        assert(!signals);
    }
    return fault == SUCCESS ? &signals : NULL;
}
static coffee_scale_lifecycle_t status(void) {
    coffee_scale_lifecycle_snapshot_t view;
    coffee_scale_memory_t memory;
    ble_addr_t selected;
    coffee_scale_lifecycle_enter();
    coffee_scale_lifecycle_snapshot_locked(&view);
    coffee_scale_memory_locked(&memory);
    assert(coffee_scale_selected_locked(&selected) && !memcmp(&selected, &peer, sizeof(peer)));
    coffee_scale_leave();
    assert(memory.internal.free_bytes == 50000 && memory.external.largest == 20001);
    return view.status;
}
int main(void) {
    now = 1;
    assert(coffee_scale_configure(1, (const uint8_t *)"01:02:03:04:05:0g") == SCALE_INVALID);
    assert(coffee_scale_configure(1, (const uint8_t *)"01:02:03.04:05:06") == SCALE_INVALID);
    assert(coffee_scale_configure(1, (const uint8_t *)"01:02:03:04:05:06") == SCALE_QUEUED);
    for (fault = ALLOC_EVENTS; fault < SUCCESS; ++fault) {
        requested = ++now;
        coffee_scale_start(NO_MEMORY);
        assert(!owned && !callback_queue && !request_queue && !live && !armed);
        assert(!callback_queue_control.live && !request_queue_control.live);
        coffee_scale_lifecycle_t state = status();
        assert(state.state == COFFEE_SCALE_DISABLED && !state.start_requested);
        assert(state.stage == COFFEE_SCALE_STAGE_MANAGER_TASK);
        assert(state.error_code == ((fault == CREATE_TIMER || fault == ARM_TIMER)
            ? TIMER_ERROR : NO_MEMORY));
    }
    assert(records == 4 && launches == 2 && stops == 3 && timers == 1);
    requested = ++now;
    coffee_scale_start(NO_MEMORY);
    assert(armed && live == 2 && launches == 3 && records == 5 && timers == 1);
    assert(status().state == COFFEE_SCALE_QUEUED);
    assert(coffee_scale_configure(0, (const uint8_t *)"01:02:03:04:05:06") == SCALE_REFUSED);
    unsigned before = allocations;
    coffee_scale_start(NO_MEMORY);
    assert(allocations == before && launches == 3);
    now = requested + coffee_scale_startup_timeout_us() - 1;
    coffee_scale_timeout(TIMEOUT);
    assert(!signals && status().state == COFFEE_SCALE_QUEUED);
    ++now;
    coffee_scale_timeout(TIMEOUT);
    coffee_scale_timeout(TIMEOUT);
    assert(signals == 1 && status().state == COFFEE_SCALE_FAILED);
    coffee_scale_report_t report = {0};
    assert(coffee_scale_report(TIMEOUT, &report) == coffee_scale_startup_timeout_us() / 1000);
    assert(report.lifecycle.status.state == COFFEE_SCALE_FAILED && report.lifecycle.status.error_code == TIMEOUT);
    assert(report.startup_age == coffee_scale_startup_timeout_us() / 1000);
    assert(report.selected && !memcmp(&report.peer, &peer, sizeof(peer)) && !report.connected);
    assert(!report.count && !report.sample.valid && !report.fresh && report.sample_age == UINT64_MAX);
    assert(report.memory.internal.free_bytes == 50000 && report.external.largest == 20001);
    assert(status().error_code == TIMEOUT && live == 2);
    return 0;
}
