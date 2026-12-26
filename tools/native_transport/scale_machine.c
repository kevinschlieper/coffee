// The complete scale task runs until each RTOS wait. The host supplies
// queues, timers and a Bookoo peripheral. Rust admits every link change.
#include "replay_task.h"
#include "scale_manager.h"
#include "bookoo_scale_lifecycle.h"
#include "coffee_ble.h"
typedef struct { uint8_t type, val[6]; } ble_addr_t;
#include "bookoo_scale_discovery.h"
#define COFFEE_BLE_ATT_RX_DIAG 1
#include "scale_status.h"
#include <stdlib.h>
#include <string.h>

extern int64_t esp_timer_get_time(void);
static bool held, pipeline, launched, armed;
static unsigned signals, packet_copies;
static replay_task_t manager;
static uint32_t generation;
static const uint8_t peer[6] = {1,2,3,4,5,6};
enum { HANDLE = 7, DONE = 14, WAIT = 1 };
void coffee_scale_lifecycle_enter(void) { assert(!held && !pipeline); held = true; }
void coffee_scale_leave(void) { assert(held); held = false; }
int32_t coffee_scale_tare_enter(void) { coffee_scale_lifecycle_enter(); return 13; }
bool coffee_scale_actual(uint16_t handle, coffee_scale_link_diag_actual_t *actual) {
    assert(!held && !pipeline && handle == HANDLE);
    *actual = (coffee_scale_link_diag_actual_t){.interval = 14, .supervision_timeout = 200};
    return true;
}
void coffee_scale_pipeline_enter(void) { assert(!held && !pipeline); pipeline = true; }
void coffee_scale_pipeline_leave(void) { assert(pipeline); pipeline = false; }
uint64_t coffee_scale_received_us(void) { assert(!held && !pipeline); return esp_timer_get_time(); }
void *coffee_scale_current_manager(void) { return &manager; }
void coffee_scale_signal_manager(void *task) {
    assert(task == &manager && !held && !pipeline);
    ++signals;
}
void coffee_scale_heap(uint8_t kind, coffee_radio_heap_t *out) {
    assert(!held && kind <= 2);
    *out = (coffee_radio_heap_t){ 65536, 32768 };
}
bool coffee_scale_packet_copy(void *packet, uint8_t *out, size_t count) {
    assert(!held && !pipeline && count <= 20);
    ++packet_copies;
    memcpy(out, packet, count);
    return true;
}

typedef struct {
    unsigned used, depth;
    size_t width;
    uint8_t *storage;
} queue_t;
static queue_t callbacks, requests;
void *coffee_scale_buffer(bool callback) {
    return callback ? calloc(COFFEE_RADIO_CALLBACKS, sizeof(coffee_radio_link_t)) :
                      calloc(COFFEE_RADIO_REQUESTS, sizeof(coffee_radio_request_t));
}
void coffee_scale_free_buffer(void *storage) { free(storage); }
void *coffee_scale_create_queue(bool callback, void *storage) {
    queue_t *queue = callback ? &callbacks : &requests;
    queue->depth = callback ? COFFEE_RADIO_CALLBACKS : COFFEE_RADIO_REQUESTS;
    queue->width = callback ? sizeof(coffee_radio_link_t) : sizeof(coffee_radio_request_t);
    queue->storage = storage;
    return queue;
}
void coffee_scale_delete_queue(bool callback, void *queue) {
    assert(queue == (callback ? &callbacks : &requests));
    memset(queue, 0, sizeof(queue_t));
}
static bool send_item(queue_t *q, const void *item) {
    if (!q || q->used == q->depth) return false;
    memcpy(q->storage + q->used++ * q->width, item, q->width);
    return true;
}
static int read_item(queue_t *q, void *item, bool take) {
    if (!q->used) return 0;
    memcpy(item, q->storage, q->width);
    if (take) memmove(q->storage, q->storage + q->width, --q->used * q->width);
    return 1;
}
bool coffee_scale_send_request_locked(void *queue, const coffee_radio_request_t *item) {
    assert(held && queue == &requests);
    return send_item(queue, item);
}
bool coffee_scale_send_callback(void *queue, const coffee_radio_link_t *event) {
    assert(!held && queue == &callbacks);
    return send_item(queue, event);
}
bool coffee_scale_take_request(void *queue, bool peek, coffee_radio_request_t *out) {
    assert(!held && queue == &requests);
    return read_item(queue, out, !peek);
}
bool coffee_scale_take_callback(void *queue, coffee_radio_link_t *out) {
    assert(!held && queue == &callbacks);
    return read_item(queue, out, true);
}
int coffee_scale_queue_depth(void *queue) {
    assert(!held && (queue == &callbacks || queue == &requests));
    return ((queue_t *)queue)->used;
}
int32_t coffee_scale_timer_create(void **timer) { *timer = &armed; return 0; }
int32_t coffee_scale_timer_arm(void *timer, uint64_t us) {
    assert(timer == &armed && !armed && us);
    armed = true;
    return 0;
}
void coffee_scale_timer_stop(void *timer) { assert(timer == &armed); armed = false; }
static void radio_task(void);
static bool preempt_creation;

static void start_and_sync(void) {
    replay_start(&manager, radio_task, WAIT);
    assert(!signals && !callbacks.used);
    coffee_scale_host_sync();
    assert(signals == 1 && callbacks.used == 1);
}

void *coffee_scale_launch_manager(void) {
    assert(!held && armed && !launched && coffee_test_scale_queue(true) == &callbacks &&
           coffee_test_scale_queue(false) == &requests);
    launched = true;
    // A higher-priority manager can reach its first wait and receive
    // HOST_SYNC before task creation returns its output handle.
    if (preempt_creation) start_and_sync();
    return &manager;
}

static void reply(coffee_radio_link_t event) {
    event.generation = generation;
    event.connection = HANDLE;
    event.received_us = coffee_scale_received_us();
    coffee_scale_queue_callback(&event);
}
static int exchange(void *ctx, uint16_t handle, uint32_t gen) {
    assert(!ctx && handle == HANDLE && gen == generation);
    reply((coffee_radio_link_t){ .kind = COFFEE_RADIO_RX_SETUP, .mtu = 64 });
    return 0;
}
static int service(void *ctx, uint16_t handle, uint32_t gen, uint16_t service_id) {
    assert(!ctx && handle == HANDLE && gen == generation && service_id == 0x0ffe);
    reply((coffee_radio_link_t){ .kind = COFFEE_RADIO_RX_SERVICE, .uuid = service_id,
                                  .start = 6, .end = 24 });
    reply((coffee_radio_link_t){ .kind = COFFEE_RADIO_RX_SERVICE, .status = DONE });
    return 0;
}
static int characteristics(void *ctx, uint16_t handle, uint32_t gen, uint16_t start, uint16_t end) {
    assert(!ctx && handle == HANDLE && gen == generation && start == 6 && end == 24);
    reply((coffee_radio_link_t){ .kind = COFFEE_RADIO_RX_CHARACTERISTIC, .uuid = 0xff11,
                                  .properties = 16, .definition = 8, .value = 9 });
    reply((coffee_radio_link_t){ .kind = COFFEE_RADIO_RX_CHARACTERISTIC, .uuid = 0xff12,
                                  .properties = 24, .definition = 15, .value = 16 });
    reply((coffee_radio_link_t){ .kind = COFFEE_RADIO_RX_CHARACTERISTIC, .status = DONE });
    return 0;
}
static int descriptors(void *ctx, uint16_t handle, uint32_t gen, uint16_t start,
                       uint16_t end, uint32_t id) {
    assert(!ctx && handle == HANDLE && gen == generation && start == 9 && end == 14 && !id);
    reply((coffee_radio_link_t){ .kind = COFFEE_RADIO_RX_DESCRIPTOR, .source = 9,
                                  .uuid = 0x2902, .value = 10 });
    reply((coffee_radio_link_t){ .kind = COFFEE_RADIO_RX_DESCRIPTOR, .status = DONE });
    return 0;
}
static int subscribe(void *ctx, uint16_t handle, uint32_t gen, uint16_t descriptor,
                     uint32_t id, const uint8_t value[2]) {
    assert(!ctx && handle == HANDLE && gen == generation && descriptor == 10 && !id);
    assert(value[0] == 1 && !value[1]);
    reply((coffee_radio_link_t){ .kind = COFFEE_RADIO_RX_WRITE,
                                  .subkind = COFFEE_RADIO_SUBSCRIBE_WRITE });
    return 0;
}

static int startup(uint8_t op, coffee_radio_turn_t *turn) {
    switch (op) {
    case COFFEE_RADIO_BEGIN:
        turn->config = (coffee_radio_config_t){
            .timeout = 16, .no_memory = 17, .invalid_state = 18, .invalid_argument = 19,
            .invalid = -1, .already = 15, .done = DONE, .cid = 4,
            .notify_flag = 16, .write_flag = 8,
        };
        break;
    case COFFEE_RADIO_INIT: case COFFEE_RADIO_HOST_START: case COFFEE_RADIO_FENCE: break;
    default: abort();
    }
    turn->now_us = coffee_scale_received_us();
    return 0;
}
static int driver(uint8_t op, coffee_radio_turn_t *turn) {
    assert(!held && !pipeline);
    switch (op) {
    case COFFEE_RADIO_WAIT: {
        // ulTaskNotifyTake(pdTRUE, ...) consumes notifications that arrived
        // during the last turn, including a write receipt from this driver.
        static unsigned taken;
        if (taken == signals && turn->wait_ms && !replay_park(&manager, WAIT)) return -1;
        taken = signals;
        break;
    }
    case COFFEE_RADIO_CLOCK: turn->now_us = coffee_scale_received_us(); break;
    case COFFEE_RADIO_ADDRESS: turn->address_type = 0; break;
    case COFFEE_RADIO_SCAN: {
        assert(turn->filter_duplicates && turn->duration_ms > 0);
        uint8_t fields[] = {3, 3, 0xfe, 0x0f};
        coffee_scale_advertisement(turn->generation, 1, peer, -38, fields, sizeof(fields));
        // The scan callback's storage is invalid before the manager runs.
        memset(fields, 0, sizeof(fields));
        coffee_radio_link_t complete = {
            .kind = COFFEE_RADIO_LINK_SCAN_COMPLETE, .generation = turn->generation,
        };
        coffee_scale_queue_callback(&complete);
        break;
    }
    case COFFEE_RADIO_CONNECT:
        assert(turn->duration_ms == 10000 && turn->address_type == 1 &&
               !memcmp(turn->address, peer, sizeof(peer)));
        generation = turn->generation;
        reply((coffee_radio_link_t){ .kind = COFFEE_RADIO_LINK_BEGIN });
        break;
    case COFFEE_RADIO_READBACK: {
        assert(turn->handles.cccd == 10);
        coffee_scale_readback_t result = { .length = 2, .connection = HANDLE, .attribute = 10, .value = {1} };
        coffee_scale_readback_reply(turn->generation, NULL, false);
        coffee_scale_readback_reply(turn->generation, &result, true);
        break;
    }
    case COFFEE_RADIO_WRITE_TARE:
    case COFFEE_RADIO_TIMER_WRITE:
        assert(turn->link.connection == HANDLE && turn->link.value == 16 &&
               turn->link.generation == generation);
        reply((coffee_radio_link_t){ .kind = COFFEE_RADIO_RX_WRITE,
            .subkind = op == COFFEE_RADIO_TIMER_WRITE ? COFFEE_RADIO_TIMER_RECEIPT : COFFEE_RADIO_TARE_WRITE });
        break;
    default: abort();
    }
    return 0;
}

static void radio_task(void) {
    coffee_radio_driver_t port = { .startup = startup, .service = driver,
        .gatt = { NULL, exchange, service, characteristics, descriptors, subscribe,
                  -1, coffee_scale_received_us } };
    coffee_scale_task(&port);
}

void replay_scale_connect(const uint8_t *address, bool preempt) {
    coffee_ble_output_stop_snapshot_t view;
    if (!address) {
        reply((coffee_radio_link_t){ .kind = COFFEE_RADIO_LINK_DISCONNECT, .status = 19 });
        replay_step(&manager, WAIT);
        assert(coffee_ble_output_stop_snapshot(&view) && !view.ready && !view.connected);
        replay_stop(&manager);
        return;
    }
    assert(!memcmp(address, peer, sizeof(peer)));
    assert(coffee_scale_configure(1, (const uint8_t *)"06:05:04:03:02:01") == SCALE_QUEUED);
    preempt_creation = preempt;
    coffee_scale_start(17);
    assert(launched);
    if (!preempt) start_and_sync();
    replay_step(&manager, WAIT);
    assert(coffee_ble_output_stop_snapshot(&view));
    assert(view.ready && view.selected && view.connected && view.connection_generation == 1);
    coffee_scale_link_diag_snapshot_t history;
    coffee_scale_link_diag_snapshot(&history);
    assert(history.status.count == 1);
    const coffee_scale_link_diag_event_t *e = history.events;
    assert(e->kind == COFFEE_SCALE_LINK_DIAG_CONNECT && e->generation == generation);
    assert(e->connection_handle == HANDLE && e->flags == COFFEE_SCALE_LINK_DIAG_ACTUAL_VALID);
    assert(e->data.actual.interval == 14 && e->data.actual.supervision_timeout == 200);
    assert(view.address_type == 1 && !memcmp(view.address, address, 6));
}

static unsigned waits;
bool coffee_scale_host_wait(void) {
    assert(!held && !pipeline && callbacks.used == 1);
    return ++waits < 2;  // A stray notification cannot restart a dead host.
}

void replay_host_failure(bool exited) {
    assert(!callbacks.used && !waits);
    unsigned before = signals;
    if (exited) coffee_scale_host_exited(-1);
    else coffee_scale_host_reset(71);
    assert(waits == (exited ? 2 : 0) && signals == before + 1);
    replay_step(&manager, WAIT);
    coffee_ble_output_stop_snapshot_t view;
    assert(coffee_ble_output_stop_snapshot(&view) && !view.ready && !view.connected);
    coffee_scale_host_sync();
    replay_step(&manager, WAIT);
    coffee_scale_report_t report = {0};
    coffee_scale_report(16, &report);
    assert(report.lifecycle.status.state == COFFEE_SCALE_FAILED &&
           report.lifecycle.status.error_code == (exited ? -1 : 71));
    replay_stop(&manager);
}

void replay_scale_sample(uint16_t weight, uint32_t sequence) {
    uint8_t packet[20] = {3, 11, 0, 0, 0, 1, '+', 0,
        (uint8_t)(weight >> 8), (uint8_t)weight, '+', 0, 17, 60};
    for (unsigned i = 0; i < 19; ++i) packet[19] ^= packet[i];
    unsigned before = signals;
    coffee_scale_receive(generation + 1, HANDLE, 9, packet, sizeof(packet));
    assert(signals == before);
    coffee_scale_receive(generation, HANDLE, 9, packet, sizeof(packet));
    assert(signals == before + 1 && packet_copies == sequence);
    memset(packet, 0, sizeof(packet)); // NimBLE reclaims the original mbuf.
    replay_step(&manager, WAIT);
    coffee_ble_output_stop_snapshot_t view;
    assert(coffee_ble_output_stop_snapshot(&view) && view.ready && view.sample_valid);
    assert(view.sample_sequence == sequence && view.sample_generation == generation &&
           view.sample_received_us == coffee_scale_received_us());
}
