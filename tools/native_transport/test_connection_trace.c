#include <assert.h>
#include <stdint.h>
#include <string.h>
#include "scale_session.h"
#include "bookoo_scale_link_diag.h"
#include "bookoo_scale_att_diag.h"
#include "bookoo_scale_att_trace.h"

static coffee_scale_att_trace_snapshot_t read_trace(void) {
    coffee_scale_att_trace_snapshot_t result;
    assert(!coffee_trace_status(&result));
    return result;
}

static coffee_scale_att_trace_record_t records[COFFEE_SCALE_ATT_TRACE_CAPACITY];
static unsigned owner_mux, queued;
static uint64_t now;
#define BLE_HS_CONN_HANDLE_NONE UINT16_MAX
#define BLE_GAP_EVENT_CONNECT 1
#define EVENT_CONNECT COFFEE_RADIO_LINK_BEGIN
#define COFFEE_BLE_ATT_RX_DIAG 1
#define portENTER_CRITICAL(m) do { assert(!*(m)); *(m) = 1; } while (0)
#define portEXIT_CRITICAL(m) do { assert(*(m)); *(m) = 0; } while (0)
static int64_t esp_timer_get_time(void) { assert(!owner_mux); return now; }
enum {
    BLE_GAP_EVENT_DISC = 2, BLE_GAP_EVENT_DISC_COMPLETE, BLE_GAP_EVENT_MTU,
    BLE_GAP_EVENT_DISCONNECT, BLE_GAP_EVENT_CONN_UPDATE_REQ,
    BLE_GAP_EVENT_L2CAP_UPDATE_REQ, BLE_GAP_EVENT_CONN_UPDATE, BLE_GAP_EVENT_ENC_CHANGE,
    BLE_GAP_EVENT_TERM_FAILURE, BLE_GAP_EVENT_NOTIFY_RX, BLE_L2CAP_CID_ATT = 4,
};
struct os_mbuf { uint16_t len; };
#define OS_MBUF_PKTLEN(m) ((m)->len)
struct ble_gap_upd_params { uint16_t itvl_min, itvl_max, latency, supervision_timeout; };
struct ble_gap_event {
    int type;
    struct { int status; uint16_t conn_handle; } connect, conn_update, enc_change, term_failure;
    struct { uint16_t conn_handle; struct ble_gap_upd_params *peer_params, *self_params; } conn_update_req;
    struct { uint16_t conn_handle, channel_id, value; } mtu;
    struct { uint16_t conn_handle, attr_handle; struct os_mbuf *om; } notify_rx;
    struct { int reason; struct { uint16_t conn_handle; } conn; } disconnect;
    struct { int reason; } disc_complete;
    struct {
        struct {uint8_t type, val[6];} addr;
        int8_t rssi;
        const uint8_t *data;
        uint8_t length_data;
    } disc;
};
#include "scale_manager.h"
typedef coffee_radio_link_t callback_event_t;
struct ble_gap_conn_desc {
    uint16_t conn_itvl, conn_latency, supervision_timeout;
    uint8_t role;
    struct { uint8_t encrypted, authenticated, bonded, authorize, key_size; } sec_state;
};
static bool expire_attempt;
static unsigned lookups;
static int ble_gap_conn_find(uint16_t handle, struct ble_gap_conn_desc *desc) {
    assert(!owner_mux && handle == 0x77);
    if (expire_attempt) {
        portENTER_CRITICAL(&owner_mux);
        assert(coffee_scale_lifecycle_take_connection_attempt_locked(31, false));
        portEXIT_CRITICAL(&owner_mux);
    }
    ++lookups;
    desc->conn_itvl = 24;
    desc->sec_state.encrypted = 1;
    return 0;
}
#include "coffee_ble_link_callbacks.inc.h"
static unsigned entries;
void coffee_scale_lifecycle_enter(void) { portENTER_CRITICAL(&owner_mux); ++entries; }
void coffee_scale_leave(void) { portEXIT_CRITICAL(&owner_mux); }
static unsigned signals, allocations;
typedef void *TaskHandle_t;
#define ulTaskNotifyTake(clear, ticks) 0
static void *xTaskGetCurrentTaskHandle(void) { return &signals; }
static void xTaskNotifyGive(void *task) {
    assert(task == &signals && !owner_mux);
    ++signals;
}
void *coffee_trace_allocate(size_t count, size_t size) {
    assert(!owner_mux && count == COFFEE_SCALE_ATT_TRACE_CAPACITY && size == sizeof(records[0]));
    return ++allocations == 1 ? NULL : records;
}
void coffee_trace_release(void *pointer) { (void)pointer; assert(false); }
static bool copy_ok;
static int os_mbuf_copydata(void *packet, int offset, size_t count, uint8_t *destination) {
    assert(!offset);
    assert(!owner_mux && count == COFFEE_SCALE_ATT_TRACE_MAX_PDU_BYTES);
    // Inspect from a second caller while the mbuf copy is in progress.
    coffee_scale_att_trace_page_t page;
    coffee_scale_att_trace_record_t out;
    unsigned before = entries;
    assert(coffee_scale_att_trace_read(1, 0, &out, &page) && !page.has_record);
    assert(entries == before + 1 && !owner_mux);
    memcpy(destination, packet, count);
    return copy_ok ? 0 : -1;
}
static int ble_gap_terminate(uint16_t handle, uint8_t reason) {
    assert(!owner_mux && handle == 0x77 && reason == 19);
    return 17;
}
bool coffee_scale_send_callback(void *queue, const callback_event_t *event) {
    assert(queue == &signals);
    assert(!owner_mux && event->kind == EVENT_CONNECT);
    if (event->generation == 30)
        assert(read_trace().connected_at_us == now);
    ++queued;
    return true;
}
void coffee_scale_pipeline_enter(void) { assert(!owner_mux); }
void coffee_scale_pipeline_leave(void) { assert(!owner_mux); }
#include "coffee_ble_event_setup.inc.h"
#include "coffee_ble_gap_callback.inc.h"

static void dispatch(struct ble_gap_event *event, uint32_t generation) {
    assert(gap_event(event, (void *)(uintptr_t)generation) == 0);
}

static void updates(void) {
    struct ble_gap_upd_params peer = {9, 15, 2, 300};
    struct ble_gap_upd_params local = {10, 14, 1, 200};
    struct ble_gap_event event = {
        .type = BLE_GAP_EVENT_CONN_UPDATE_REQ,
        .conn_update_req = {0x77, &peer, &local}
    };
    dispatch(&event, 30);
    assert(peer.itvl_min == 9 && local.itvl_min == 10);
    event.type = BLE_GAP_EVENT_L2CAP_UPDATE_REQ;
    event.conn_update_req.self_params = NULL;
    dispatch(&event, 30);
    memset(&peer, 0, sizeof(peer));
    memset(&local, 0, sizeof(local));
    event.type = BLE_GAP_EVENT_CONN_UPDATE;
    event.conn_update.conn_handle = 0x77;
    event.conn_update.status = 7;
    dispatch(&event, 30);
    event.type = BLE_GAP_EVENT_ENC_CHANGE;
    event.enc_change.conn_handle = 0x77;
    dispatch(&event, 30);
    coffee_scale_link_diag_snapshot_t history;
    coffee_scale_link_diag_snapshot(&history);
    assert(history.status.count == 5 && lookups == 2);
    const coffee_scale_link_diag_event_t *e = history.events;
    assert(e[1].kind == COFFEE_SCALE_LINK_DIAG_CONN_UPDATE_REQUEST);
    assert(e[1].flags == (COFFEE_SCALE_LINK_DIAG_PEER_PARAMS_VALID |
                          COFFEE_SCALE_LINK_DIAG_SELF_PARAMS_VALID));
    assert(e[1].data.update_request.peer.interval_max == 15);
    assert(e[1].data.update_request.self.supervision_timeout == 200);
    assert(e[2].kind == COFFEE_SCALE_LINK_DIAG_L2CAP_UPDATE_REQUEST);
    assert(e[2].flags == COFFEE_SCALE_LINK_DIAG_PEER_PARAMS_VALID);
    assert(e[2].data.update_request.peer.latency == 2);
    assert(e[3].kind == COFFEE_SCALE_LINK_DIAG_CONN_UPDATE && e[3].status == 7 && !e[3].flags);
    assert(e[4].kind == COFFEE_SCALE_LINK_DIAG_ENCRYPTION_CHANGE);
    assert(e[4].flags == COFFEE_SCALE_LINK_DIAG_ACTUAL_VALID);
    assert(e[4].data.actual.interval == 24);
}

int main(void) {
    coffee_test_scale_queues(&signals, NULL);
    coffee_test_scale_enter();
    scale_connect();
    assert(coffee_scale_lifecycle_transition_locked(COFFEE_SCALE_CONNECTING,
        COFFEE_SCALE_STAGE_CONNECT, 11));
    unsigned before = entries;
    coffee_ble_diag_att_dispatch(0x77, 0x1b);
    coffee_ble_diag_att_notify_pullup_failed(0x77, -7);
    coffee_ble_diag_att_notify_rx(0x77, 9);
    assert(entries == before + 3 && !owner_mux);
    // A competing cancellation while NimBLE holds its own lock must not
    // attach a stale descriptor to the history of the next connection.
    assert(coffee_scale_lifecycle_begin_attempt_locked(31));
    expire_attempt = true;
    struct ble_gap_event event = {.type = BLE_GAP_EVENT_CONNECT, .connect = {.conn_handle = 0x77}};
    now = 90;
    dispatch(&event, 31);
    expire_attempt = false;
    assert(lookups == 1 && queued == 1 && signals == 1);
    lookups = queued = signals = 0;
    assert(coffee_scale_lifecycle_begin_attempt_locked(30));
    now = 100;
    coffee_trace_receipt_t reply;
    coffee_trace_arm(45, &reply);
    assert(!reply.available && reply.failed && !reply.id && !signals);
    coffee_trace_arm(45, &reply);
    assert(reply.available && !reply.failed && reply.id == 1 && signals == 1);
    coffee_trace_arm(45, &reply);
    assert(!reply.id && reply.available && !reply.failed && signals == 1 && allocations == 2);
    assert(read_trace().arm_deadline_us == now + 45000000);
    now = 101;
    coffee_ble_diag_att_trace_connection_birth(0x77, 29);
    coffee_ble_diag_att_trace_connection_birth(BLE_HS_CONN_HANDLE_NONE, 30);
    assert(!read_trace().connection_birth_seen);
    dispatch(&event, 29);
    assert(!lookups);
    assert(!read_trace().connected_at_us);
    now = 105;
    coffee_ble_diag_att_trace_connection_birth(0x77, 30);
    assert(read_trace().connection_birth_seen && !read_trace().connected_at_us);
    now = 120;
    dispatch(&event, 30);
    coffee_scale_link_diag_snapshot_t history;
    before = entries;
    coffee_scale_link_diag_snapshot(&history);
    assert(entries == before + 1 && !owner_mux);
    coffee_scale_att_rx_diag_t counters;
    coffee_scale_att_rx_diag_snapshot(&counters);
    assert(counters.all == 1 && counters.notify == 1 && counters.notify_pullup_failures == 1);
    assert(counters.notify_pullup_result == -7 && counters.last_connection_handle == 0x77);
    assert(lookups == 1 && history.status.count == 1);
    const coffee_scale_link_diag_event_t *link = &history.events[0];
    assert(link->kind == COFFEE_SCALE_LINK_DIAG_CONNECT);
    assert(link->generation == 30 && link->connection_handle == 0x77);
    assert(link->time_us == now && !link->status);
    assert(link->flags & COFFEE_SCALE_LINK_DIAG_ACTUAL_VALID);
    assert(link->data.actual.interval == 24);
    assert(link->data.actual.security_flags == COFFEE_SCALE_LINK_DIAG_SECURITY_ENCRYPTED);
    assert(queued == 2 && read_trace().connection_birth_at_us == 105);
    updates();
    assert(coffee_scale_lifecycle_take_connection_attempt_locked(30, true));
    uint8_t bytes[600];
    memset(bytes, 0x5a, sizeof(bytes));
    copy_ok = true;
    const uint64_t rx = coffee_trace_packet(1, 0x77, 4, bytes, sizeof(bytes));
    copy_ok = false;
    const uint64_t tx = coffee_trace_packet(2, 0x77, 4, bytes, sizeof(bytes));
    assert(rx && tx && tx != rx);
    coffee_trace_finish(tx, 51);
    coffee_trace_finish(rx, 29);
    assert(coffee_trace_fault(0x77, 4, 33));
    assert(coffee_trace_timeout(0x77, 4, 22, 99, 19) == 17);
    coffee_scale_att_trace_snapshot_t captured = read_trace();
    assert(captured.record_count == 3 && captured.copy_failures == 2 && captured.truncated_packets == 2);
    assert(captured.gattc_timeout_seen && captured.terminate_result == 17);
    assert(captured.gattc_timeout_status == 99 && captured.gattc_timeout_generation == 30);
    coffee_scale_att_trace_page_t page;
    coffee_scale_att_trace_record_t out;
    assert(coffee_scale_att_trace_read(1, 0, &out, &page) && page.has_record);
    assert(out.direction == 1 && out.result == 29 && out.captured_length == 527);
    assert(!memcmp(out.pdu, bytes, 527) && out.flags == COFFEE_SCALE_ATT_TRACE_FLAG_TRUNCATED);
    assert(coffee_scale_att_trace_read(1, 1, &out, &page) && out.result == 51);
    assert(out.direction == 2 && !out.captured_length && (out.flags & COFFEE_SCALE_ATT_TRACE_FLAG_COPY_FAILED));
    assert(coffee_scale_att_trace_read(1, 2, &out, &page) && out.result == 33);
    assert((out.flags & COFFEE_SCALE_ATT_TRACE_FLAG_NO_PDU) && page.at_end);
    coffee_trace_stop(&reply);
    assert(reply.stopped && reply.state == COFFEE_SCALE_ATT_TRACE_STOPPED && signals == 4);
    coffee_trace_arm(1, &reply);
    assert(reply.id == 2 && signals == 5 && allocations == 2);
    return 0;
}
