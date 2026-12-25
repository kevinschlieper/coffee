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
uint64_t coffee_scale_received_us(void) { assert(!owner_mux); return now; }
struct ble_gap_event { struct { int status; uint16_t conn_handle; } connect; };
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
#include "link.inc"
static unsigned entries;
void coffee_scale_lifecycle_enter(void) { portENTER_CRITICAL(&owner_mux); ++entries; }
void coffee_scale_leave(void) { portEXIT_CRITICAL(&owner_mux); }
static unsigned signals, allocations;
void *coffee_scale_current_manager(void) { return &signals; }
void coffee_scale_signal_manager(void *task) {
    assert(task == &signals && !owner_mux);
    ++signals;
}
void *coffee_trace_allocate(size_t count, size_t size) {
    assert(!owner_mux && count == COFFEE_SCALE_ATT_TRACE_CAPACITY && size == sizeof(records[0]));
    return ++allocations == 1 ? NULL : records;
}
void coffee_trace_release(void *pointer) { (void)pointer; assert(false); }
static bool copy_ok;
bool coffee_scale_packet_copy(void *packet, uint8_t *destination, size_t count) {
    assert(!owner_mux && count == COFFEE_SCALE_ATT_TRACE_MAX_PDU_BYTES);
    // Inspect from a second caller while the mbuf copy is in progress.
    coffee_scale_att_trace_page_t page;
    coffee_scale_att_trace_record_t out;
    unsigned before = entries;
    assert(coffee_scale_att_trace_read(1, 0, &out, &page) && !page.has_record);
    assert(entries == before + 1 && !owner_mux);
    memcpy(destination, packet, count);
    return copy_ok;
}
int32_t coffee_trace_terminate(uint16_t handle, uint8_t reason) {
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
#include "birth.inc"
static void connected(struct ble_gap_event *event, uint32_t generation) {
    void *argument = (void *)(uintptr_t)generation;
    callback_event_t copy = {.received_us = now};
    switch (BLE_GAP_EVENT_CONNECT) {
#include "gap.inc"
    }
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
    link_diag_record_actual_event(COFFEE_SCALE_LINK_DIAG_CONNECT, 0x77, 31, 0, 90);
    expire_attempt = false;
    assert(lookups == 1);
    lookups = 0;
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
    struct ble_gap_event event = {.connect = {.conn_handle = 0x77}};
    connected(&event, 29);
    assert(!lookups);
    assert(!read_trace().connected_at_us);
    now = 105;
    coffee_ble_diag_att_trace_connection_birth(0x77, 30);
    assert(read_trace().connection_birth_seen && !read_trace().connected_at_us);
    now = 120;
    connected(&event, 30);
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
