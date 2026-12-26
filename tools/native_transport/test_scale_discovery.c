// Platform substitutions are the NimBLE peer type, driver results and clock.
#include "scale_session.h"
#include "bookoo_scale_link_diag.h"
#include "bookoo_scale_gatt.h"
#include "scale_manager.h"
#include "bookoo_scale_timer.h"
#include <string.h>
typedef struct { uint8_t type, val[6]; } ble_addr_t;
#include "bookoo_scale_discovery.h"

static int held;
static unsigned signals, copies;
static bool copy_ok;
static bool queue_accepts;
static unsigned sends, recorded;
static uint8_t expected_probe;
static uint32_t expected_id;
bool coffee_scale_send_request_locked(void *queue, const coffee_radio_request_t *item) {
    assert(queue == &sends);
    assert(held == 1);
    if (expected_probe) {
        assert(item->kind == COFFEE_RADIO_LINK_PROBE && item->probe_kind == expected_probe);
        assert(item->id == expected_id);
    } else {
        assert(item->kind == COFFEE_RADIO_LINK_DISCOVERY && !item->id);
    }
    ++sends;
    return queue_accepts;
}
#include "scale_sensor.h"
bool coffee_sensor_send_scale(const coffee_shot_scale_event_t *event, uint32_t *depth) {
    assert(!held && !sensor_lock && event->generation == 1 && event->address_type == 0);
    assert(event->reason == COFFEE_SHOT_SCALE_REASON_DEVICE_SELECTION);
    assert(event->quality_flags == COFFEE_SHOT_SCALE_QUALITY_DEVICE_SELECTION);
    assert(event->received_us == 400 && !memcmp(event->address, (uint8_t[]){1,2,3,4,5,6}, 6));
    *depth = ++recorded;
    return true;
}
void coffee_scale_lifecycle_enter(void) { assert(!held); held = 1; }
void coffee_scale_leave(void) { assert(held == 1); held = 0; }
bool coffee_scale_actual(uint16_t handle, coffee_scale_link_diag_actual_t *actual) {
    (void)handle; (void)actual;
    return false;
}
void coffee_scale_pipeline_enter(void) { assert(!held); held = 2; }
void coffee_scale_pipeline_leave(void) { assert(held == 2); held = 0; }
bool coffee_scale_packet_copy(void *packet, uint8_t *out, size_t count) {
    assert(!held && packet && count == COFFEE_SCALE_FRAME_BYTES);
    ++copies;
    if (copy_ok) memcpy(out, packet, count);
    return copy_ok;
}
uint64_t coffee_scale_received_us(void) { assert(!held); return 400 + copies; }
void *coffee_scale_current_manager(void) { return &signals; }
void coffee_scale_signal_manager(void *task) {
    assert(task == &signals && !held);
    ++signals;
}

static bool accept_callback;
static coffee_radio_link_t callback;
bool coffee_scale_send_callback(void *queue, const coffee_radio_link_t *event) {
    assert(queue == &copies);
    assert(!held);
    callback = *event;
    return accept_callback;
}

static void callbacks(void) {
    coffee_scale_lifecycle_reset_host();
    const unsigned before = signals;
    const uint8_t address[] = {6, 5, 4, 3, 2, 1};
    uint8_t report[32];
    for (unsigned i = 0; i < sizeof(report); ++i) report[i] = i + 1;
    coffee_scale_advertisement(93, 1, address, -42, report, sizeof(report));
    assert(callback.kind == COFFEE_RADIO_LINK_ADVERTISEMENT && callback.generation == 93);
    assert(callback.address_type == 1 && !memcmp(callback.address, address, sizeof(address)));
    assert(callback.rssi == -42 && callback.length == 31 &&
           !memcmp(callback.advertisement, report, callback.length));
    assert(callback.received_us == 400 && signals == before + 1);
    coffee_radio_link_t event = {0};
    event.kind = COFFEE_RADIO_LINK_DISCONNECT;
    event.received_us = 123;
    coffee_scale_queue_callback(&event);
    assert(callback.received_us == 123 && signals == before + 2);
    accept_callback = true;
    coffee_scale_queue_callback(&event);
    uint32_t dropped, advertisements;
    coffee_scale_drops_locked(&dropped, &advertisements);
    assert(dropped == 2 && advertisements == 1 && signals == before + 3 && !held);
}

static const ble_addr_t saved = { 1, {1, 2, 3, 4, 5, 6} };
static const scale_candidate_t known = { .address_type = 1, .address = {1, 2, 3, 4, 5, 6},
    .rssi = -42, .name = "saved" };
static const scale_candidate_t other = { .address_type = 0, .address = {1, 2, 3, 4, 5, 6},
    .rssi = -36, .has_service = true, .name = "other" };

static void reconnect(void) {
    coffee_scale_lifecycle_reset_host();
    assert(coffee_scale_configure_locked(&saved));
    assert(coffee_scale_lifecycle_request_start_locked(1));
    coffee_scale_lifecycle_start_error_locked(-5, 2);
    assert(coffee_scale_lifecycle_request_start_locked(3));
    assert(coffee_scale_lifecycle_begin_activation_locked(4));
    assert(coffee_scale_lifecycle_nimble_init_result_locked(0, 5));
    assert(coffee_scale_lifecycle_host_task_result_locked(0, 6));
    assert(coffee_scale_lifecycle_on_sync_locked(7));
    assert(coffee_scale_selected_locked(NULL));
    assert(coffee_scale_configure_locked(&saved));
    ble_addr_t different = saved;
    different.type = 0;
    assert(!coffee_scale_configure_locked(&different));
    assert(scale_view().status.state == COFFEE_SCALE_RECONNECTING);
}

static uint32_t scan(int32_t duration) {
    int32_t ms = 0;
    uint32_t generation = coffee_scale_scan_begin_locked(&ms);
    assert(generation && ms == duration);
    assert(!coffee_scale_scan_begin_locked(&ms));
    return generation;
}

static void exact_peer_after_retry(void) {
    reconnect();
    ble_addr_t peer = {0};
    uint32_t first = scan(2000);
    assert(!coffee_scale_reserve_scan_locked());
    assert(coffee_scale_scan_observe_locked(first, &other));
    assert(!coffee_scale_scan_finish_locked(first, 0, 10, &peer));
    assert(coffee_scale_lifecycle_take_retry_locked(500010));
    uint32_t second = scan(2000);
    assert(first != second);
    assert(coffee_scale_scan_observe_locked(first, &known));
    assert(!coffee_scale_scan_finish_locked(first, -10, 500020, &peer));
    assert(coffee_scale_lifecycle_retry_deadline_locked() == UINT64_MAX);
    assert(coffee_scale_scan_observe_locked(second, &known));
    assert(scale_view().status.state == COFFEE_SCALE_RECONNECTING);
    assert(coffee_scale_scan_finish_locked(second, 0, 500030, &peer));
    assert(!memcmp(&peer, &saved, sizeof(peer)));
    assert(scale_view().status.state == COFFEE_SCALE_CONNECTING);
    assert(!coffee_scale_scan_finish_locked(second, 0, 500031, &peer));

    // The address returned by the scan is a detached copy. A stale
    // completion and a failed dial must never attach it to a new link.
    ble_addr_t out = saved;
    const ble_addr_t empty = {0};
    assert(coffee_scale_lifecycle_begin_attempt_locked(31));
    coffee_scale_dial_started_locked(31, &peer);
    assert(!coffee_scale_finish_connection_locked(4, 30, true));
    assert(!coffee_scale_peer_locked(&out.type, out.val));
    assert(!memcmp(&out, &empty, sizeof(out)));
    assert(coffee_scale_finish_connection_locked(4, 31, false));
    assert(!coffee_scale_peer_locked(&out.type, out.val));
    assert(coffee_scale_lifecycle_begin_attempt_locked(32));
    coffee_scale_dial_started_locked(32, &peer);
    peer.type = 0;
    coffee_scale_dial_started_locked(31, &peer);
    assert(coffee_scale_finish_connection_locked(4, 32, true));
    assert(coffee_scale_peer_locked(&out.type, out.val));
    assert(!memcmp(&out, &saved, sizeof(out)));
    assert(coffee_scale_disconnected_locked(4, 32, 0));
    assert(!coffee_scale_peer_locked(&out.type, out.val));
    assert(!memcmp(&out, &empty, sizeof(out)));
    assert(coffee_scale_selected_locked(&out));
    assert(!memcmp(&out, &saved, sizeof(out)));
}

static void manual_requests(void) {
    reconnect();
    scale_connect();
    ble_addr_t peer = {0};
    unsigned before = signals;
    assert(coffee_scale_scan() == SCALE_REFUSED && !sends);
    coffee_test_scale_queues(&copies, &sends);
    assert(coffee_scale_scan() == SCALE_FULL && sends == 1 && signals == before);
    queue_accepts = true;
    assert(coffee_scale_scan() == SCALE_QUEUED && sends == 2 && signals == before + 1);
    assert(coffee_scale_manual_queued_locked());
    assert(coffee_scale_scan() == SCALE_REFUSED && sends == 2);
    assert(coffee_scale_next_discovery_locked(10, &peer) == SCALE_STOP_SCAN);
    assert(coffee_scale_waiting_locked());
    assert(!coffee_scale_reserve_scan_locked());
    assert(coffee_scale_link_locked().terminating);
    assert(coffee_scale_disconnected_locked(7, 1, 0));
    assert(coffee_scale_recover_locked(19, 11, false) == SCALE_RECOVERY_RETRY);
    assert(coffee_scale_resume_locked(12, &peer) == SCALE_SCAN);
    assert(coffee_scale_resume_locked(13, &peer) == SCALE_IDLE);
    uint32_t gen = scan(8000);
    assert(coffee_scale_scan_observe_locked(gen, &known));
    assert(coffee_scale_scan_observe_locked(gen, &other));
    scale_candidate_t row = other;
    row.name[0] = 0;
    row.rssi = 127;
    assert(coffee_scale_scan_observe_locked(gen, &row));
    for (unsigned i = 2; i < COFFEE_BLE_MAX_CANDIDATES; ++i) {
        row.address[0] = i;
        assert(coffee_scale_scan_observe_locked(gen, &row));
    }
    row.address[0] = 99;
    assert(!coffee_scale_scan_observe_locked(gen, &row));
    uint32_t callbacks_lost, advertisements_lost;
    coffee_scale_drops_locked(&callbacks_lost, &advertisements_lost);
    assert(callbacks_lost == 0 && advertisements_lost == 1);
    assert(!coffee_scale_scan_finish_locked(gen, 0, 15, &peer));
    assert(scale_view().status.state == COFFEE_SCALE_SELECTABLE);
    uint32_t generation;
    scale_candidate_t candidates[COFFEE_BLE_MAX_CANDIDATES];
    assert(coffee_scale_candidates_locked(candidates, &generation) == COFFEE_BLE_MAX_CANDIDATES);
    assert(generation == gen && !strcmp(candidates[1].name, "other"));
    assert(candidates[1].rssi == -36 && candidates[1].has_service);

    assert(coffee_scale_select(1, gen - 1, &row) == SCALE_REFUSED);
    assert(coffee_scale_select(8, gen, &row) == SCALE_REFUSED && sends == 2);
    queue_accepts = false;
    assert(coffee_scale_select(1, gen, &row) == SCALE_FULL);
    assert(!recorded && signals == before + 1 && sends == 3);
    assert(coffee_scale_selected_locked(&peer) && peer.type == 1);
    scale_connect();
    queue_accepts = true;
    assert(coffee_scale_select(1, gen, &row) == SCALE_QUEUED);
    assert(recorded == 1 && signals == before + 2 && sends == 4);
    assert(row.rssi == -36 && !strcmp(row.name, "other"));
    assert(coffee_scale_fence_locked(7, 1));
    assert(coffee_scale_next_discovery_locked(20, &peer) == SCALE_IDLE);
    assert(coffee_scale_waiting_locked());
    assert(coffee_scale_disconnected_locked(7, 1, 0));
    assert(coffee_scale_recover_locked(19, 21, false) == SCALE_RECOVERY_RETRY);
    assert(coffee_scale_resume_locked(22, &peer) == SCALE_CONNECT);
    assert(peer.type == 0 && !memcmp(peer.val, other.address, 6));
    assert(!coffee_scale_waiting_locked());
}

static void disconnect_before_dequeue(void) {
    coffee_scale_lifecycle_reset_host();
    scale_connect();
    ble_addr_t peer = {0};
    assert(coffee_scale_reserve_scan_locked());
    coffee_scale_submitted_locked(true);
    assert(coffee_scale_disconnected_locked(7, 1, 0));
    assert(coffee_scale_recover_locked(19, 30, true) == SCALE_RECOVERY_RETRY);
    assert(!coffee_scale_waiting_locked());
    assert(coffee_scale_resume_locked(31, &peer) == SCALE_IDLE);
    assert(coffee_scale_lifecycle_retry_deadline_locked() == 500030);
    assert(coffee_scale_next_discovery_locked(33, &peer) == SCALE_SCAN);
    assert(coffee_scale_lifecycle_retry_deadline_locked() == UINT64_MAX);
    coffee_scale_scan_error_locked(4, 34);
    assert(scale_view().status.state == COFFEE_SCALE_SELECTABLE);
    assert(coffee_scale_reserve_scan_locked());
    coffee_scale_submitted_locked(false);
    assert(!coffee_scale_manual_queued_locked());
}

static void mtu(void) {
    reconnect();
    const uint16_t att = 4;
    uint64_t observed = 0;
    assert(coffee_scale_lifecycle_transition_locked(COFFEE_SCALE_CONNECTING,
        COFFEE_SCALE_STAGE_CONNECT, 8));
    assert(coffee_scale_lifecycle_begin_attempt_locked(41));
    assert(!coffee_scale_record_mtu_locked(0, 40, att, att, 100, 8));
    assert(!coffee_scale_record_mtu_locked(0, 41, 5, att, 100, 9));
    assert(!coffee_scale_record_mtu_locked(0, 41, att, att, 22, 10));
    coffee_radio_link_t update = { .kind = COFFEE_RADIO_RX_PEER, .source = att, .channel = att,
        .generation = 40, .mtu = 100, .received_us = 11 };
    accept_callback = true;
    coffee_scale_queue_callback(&update);
    assert(!signals);
    update.generation = 41;
    coffee_scale_queue_callback(&update);
    assert(signals == 1 && callback.received_us == 11);
    assert(coffee_scale_finish_connection_locked(0, 41, true));
    assert(coffee_scale_record_mtu_locked(0, 41, att, att, 100, 12));
    assert(!coffee_scale_record_mtu_locked(0, 41, att, att, 101, 13));
    assert(!coffee_scale_record_mtu_locked(1, 41, att, att, 100, 14));
    assert(!coffee_scale_finish_connection_locked(0, 40, false));
    assert(!coffee_scale_fence_locked(0, 40));
    assert(coffee_scale_peer_mtu_locked(0, 41, att, &observed) == 100 && observed == 11);
    assert(!coffee_scale_peer_mtu_locked(1, 41, att, &observed) && !observed);
    assert(coffee_scale_fence_locked(0, 41));
    assert(!coffee_scale_record_mtu_locked(0, 41, att, att, 100, 15));
    assert(!coffee_scale_peer_mtu_locked(0, 41, att, &observed));
    assert(coffee_scale_disconnected_locked(0, 41, 0));
    assert(coffee_scale_recover_locked(19, 16, true) == SCALE_RECOVERY_RETRY);
    scale_connect_as(0, 42);
    assert(!coffee_scale_record_mtu_locked(0, 41, att, att, 100, 17));
    assert(coffee_scale_record_mtu_locked(0, 42, att, att, 23, 18));
    assert(coffee_scale_peer_mtu_locked(0, 42, att, &observed) == 23 && observed == 18);
}

static void probe(void) {
    const uint32_t mtu = COFFEE_SCALE_DIAG_PROBE_MTU;
    const uint32_t command = COFFEE_SCALE_DIAG_PROBE_COMMAND_NOTIFICATIONS;
    uint32_t id = 0, generation = 0;
    uint16_t handle = 0, value = 0, descriptor = 0;
    coffee_scale_diag_probe_t view;
    reconnect();
    queue_accepts = true;
    coffee_test_scale_queues(&copies, &sends);
    assert(coffee_scale_probe(mtu, &id) == SCALE_REFUSED);
    scale_connect_as(7, 2);
    coffee_scale_handles_locked(&(coffee_radio_handles_t){ .mtu = 247 });
    coffee_test_scale_queues(&copies, NULL);
    assert(coffee_scale_probe(mtu, &id) == SCALE_REFUSED);
    assert(!sends && !signals);
    coffee_test_scale_queues(&copies, &sends);
    expected_probe = mtu;
    expected_id = 1;
    assert(coffee_scale_probe(mtu, &id) == SCALE_QUEUED && id == 1);
    assert(coffee_scale_probe_busy_locked() && signals == 1);
    assert(coffee_scale_probe(command, &id) == SCALE_BUSY && signals == 1 && sends == 1);
    assert(coffee_scale_probe_start_locked(mtu, 1, true, -1, &handle, &generation));
    assert(handle == 7 && generation == 2);
    assert(coffee_scale_probe_generation_locked(1, 7) == 2);
    assert(!coffee_scale_probe_generation_locked(1, 8));
    assert(!coffee_scale_probe_matches_locked(command, 1, 7, 2));
    assert(!coffee_scale_probe_matches_locked(mtu, 1, 7, 3));
    assert(coffee_scale_probe_finish_locked(1, 7, 2, 0, 247));

    // Queue full. The last result stays visible and the next ID is unchanged.
    expected_probe = command;
    expected_id = 2;
    queue_accepts = false;
    assert(coffee_scale_probe(command, &id) == SCALE_FULL && sends == 2 && signals == 1);
    coffee_scale_probe_snapshot_locked(&view, &value, &descriptor);
    assert(view.state == COFFEE_SCALE_DIAG_STATE_COMPLETE && view.request_id == 1);
    assert(view.value == 247 && value == 247 && !descriptor && !view.status);
    queue_accepts = true;
    assert(coffee_scale_probe(command, &id) == SCALE_QUEUED && id == 2 && signals == 2);
    assert(coffee_scale_probe_start_locked(command, 2, true, -1, &handle, &generation));
    coffee_radio_link_t delayed = { .kind = COFFEE_RADIO_RX_DESCRIPTOR,
        .subkind = COFFEE_RADIO_PROBE_DESC, .connection = 7, .request_id = 1 };
    accept_callback = true;
    coffee_scale_queue_callback(&delayed);
    assert(!delayed.generation);
    delayed.request_id = 2;
    coffee_scale_queue_callback(&delayed);
    assert(delayed.generation == 2);
    assert(!coffee_scale_probe_generation_locked(1, 7));
    assert(!coffee_scale_probe_finish_locked(1, 7, 2, 0, 23));
    assert(coffee_scale_probe_matches_locked(command, 2, 7, 2));
    coffee_scale_probe_descriptor_locked(2, 7, 2, 12);
    coffee_scale_probe_descriptor_locked(1, 7, 2, 18);
    assert(!coffee_scale_disconnected_locked(7, 1, -6));
    coffee_scale_probe_snapshot_locked(&view, &value, &descriptor);
    assert(descriptor == 12 && coffee_scale_probe_matches_locked(command, 2, 7, 2));
    assert(coffee_scale_disconnected_locked(7, 2, -5));
    assert(!coffee_scale_probe_finish_locked(2, 7, 2, 0, 17));
    coffee_scale_probe_snapshot_locked(&view, &value, &descriptor);
    assert(view.state == COFFEE_SCALE_DIAG_STATE_UNKNOWN && view.status == -5);
    assert(!descriptor && !value);
    assert(coffee_scale_recover_locked(19, 10, true) == SCALE_RECOVERY_RETRY);
    scale_connect_as(7, 3);
    coffee_scale_probe_snapshot_locked(&view, &value, &descriptor);
    assert(!descriptor && !value && view.state == COFFEE_SCALE_DIAG_STATE_UNKNOWN);
    expected_probe = mtu;
    expected_id = 3;
    assert(coffee_scale_probe(mtu, &id) == SCALE_QUEUED && id == 3 && signals == 5);
    assert(coffee_scale_probe_start_locked(mtu, id, true, -1, &handle, &generation));
    assert(!coffee_scale_probe_finish_locked(2, 7, 2, 0, 17));
    assert(coffee_scale_probe_finish_locked(3, 7, 3, 0, 247));

    // One descriptor read per subscription, fenced against late callbacks
    // and a second empty completion. Tare and probes wait for this read.
    coffee_scale_readback_t snapshot;
    coffee_scale_readback_snapshot_locked(&snapshot);
    assert(snapshot.status == -1 && !snapshot.started && !snapshot.seen);
    assert(!coffee_scale_readback_begin_locked(6, 12));
    assert(coffee_scale_readback_begin_locked(7, 12) == 3);
    assert(!coffee_scale_readback_begin_locked(7, 12));
    assert(coffee_scale_probe_busy_locked());
    assert(coffee_scale_probe(mtu, &id) == SCALE_REFUSED && signals == 5);
    coffee_scale_readback_t response = { .connection = 7, .attribute = 11 };
    coffee_scale_readback_reply(3, &response, true);
    coffee_scale_readback_reply(3, &response, false);
    response.attribute = 12;
    coffee_scale_readback_reply(3, NULL, false);
    coffee_scale_readback_reply(2, &response, true);
    coffee_scale_readback_snapshot_locked(&snapshot);
    assert(snapshot.status == -2 && snapshot.started && !snapshot.seen);
    response.length = 5;
    response.value[0] = 1;
    response.value[1] = 9;
    coffee_scale_readback_reply(3, &response, true);
    response.status = -7;
    coffee_scale_readback_result_locked(3, &response, false, true);
    coffee_scale_readback_snapshot_locked(&snapshot);
    assert(snapshot.seen && !snapshot.status && snapshot.attribute == 12);
    assert(snapshot.length == 5 && snapshot.value[0] == 1 && snapshot.value[1] == 9);
    assert(!coffee_scale_probe_busy_locked());
    assert(!coffee_scale_readback_begin_locked(7, 12));
    assert(coffee_scale_disconnected_locked(7, 3, 19));
    assert(coffee_scale_recover_locked(19, 20, true) == SCALE_RECOVERY_RETRY);
    scale_connect_as(7, 4);
    assert(coffee_scale_readback_begin_locked(7, 16) == 4);
    response = (coffee_scale_readback_t){ .connection = 7, .status = -5 };
    coffee_scale_readback_result_locked(4, &response, false, true);
    coffee_scale_readback_snapshot_locked(&snapshot);
    assert(snapshot.status == -5 && snapshot.seen && !snapshot.attribute);
}

static void fence(void) {
    reconnect();
    assert(coffee_scale_lifecycle_transition_locked(COFFEE_SCALE_CONNECTING,
        COFFEE_SCALE_STAGE_CONNECT, 8));
    assert(coffee_scale_lifecycle_begin_attempt_locked(41));
    assert(coffee_scale_finish_connection_locked(0, 41, true));
    coffee_scale_handles_locked(&(coffee_radio_handles_t){ .command = 9, .notify = 8, .cccd = 10 });
    assert(coffee_scale_link_locked().command == 9);
    coffee_scale_ingress(0, 8);
    coffee_scale_ingress(2, 9);
    assert(!coffee_scale_fence_locked(0, 40));
    assert(!coffee_scale_fence_locked(1, 41));
    assert(coffee_scale_fence_locked(0, 41));
    assert(coffee_scale_link_locked().disconnecting);
    assert(coffee_scale_disconnected_locked(0, 41, 0));
    assert(!coffee_scale_disconnected_locked(0, 41, 0));
    assert(coffee_scale_recover_locked(19, 10, true) == SCALE_RECOVERY_RETRY);
    scale_connect_as(0, 42);
    coffee_radio_handles_t handles;
    uint64_t since;
    assert(coffee_scale_gatt_status_locked(&handles, &since) == 5);
    assert(!handles.command && !handles.notify && !handles.cccd && !since);
    assert(!coffee_scale_timer_link_locked().ready);
    coffee_scale_handles_locked(&(coffee_radio_handles_t){ .command = 12, .notify = 11, .cccd = 13 });
    assert(coffee_scale_ready_locked(99) == 13);
    assert(coffee_scale_gatt_status_locked(&handles, &since) == 6);
    assert(handles.notify == 11 && handles.command == 12 && since == 99);
    assert(coffee_scale_timer_link_locked().ready_us == 99);
    coffee_scale_notifications_t notices;
    coffee_scale_notifications_locked(&notices);
    assert(notices.ingress == 1 && !notices.ingress_connection && notices.ingress_attribute == 8);
    uint8_t bytes[COFFEE_SCALE_FRAME_BYTES] = {0x5a};
    coffee_scale_handoff_init();
    coffee_scale_receive(41, 0, 11, bytes, sizeof(bytes));
    coffee_scale_receive(42, 0, 8, bytes, sizeof(bytes));
    coffee_scale_receive(42, 0, 11, NULL, 0);
    assert(!copies && !signals);
    coffee_scale_receive(42, 0, 11, bytes, sizeof(bytes));
    assert(copies == 1 && !signals);
    copy_ok = true;
    for (unsigned i = 0; i < COFFEE_SCALE_HANDOFF_CAPACITY; ++i) {
        bytes[1] = i;
        coffee_scale_receive(42, 0, 11, bytes, sizeof(bytes));
    }
    coffee_scale_receive(42, 0, 11, bytes, SIZE_MAX);
    assert(!held && signals == COFFEE_SCALE_HANDOFF_CAPACITY && copies == signals + 2);
    coffee_scale_raw_frame_t frames[COFFEE_SCALE_HANDOFF_CAPACITY];
    uint32_t lost;
    uint64_t first, last;
    assert(coffee_scale_handoff_take(frames, COFFEE_SCALE_HANDOFF_CAPACITY,
        &lost, &first, &last) == signals);
    assert(lost == 1 && first == 400 + copies && last == first);
    for (unsigned i = 0; i < signals; ++i) {
        assert(frames[i].generation == 42 && frames[i].received_us == 402 + i);
        assert(frames[i].bytes[0] == 0x5a && frames[i].bytes[1] == i);
    }
    coffee_scale_notifications_locked(&notices);
    assert(notices.matches == copies && notices.callbacks == copies + 3 && notices.rejections == 3);
    assert(notices.copies_failed == 1 && notices.handoffs_failed == 1 && notices.reason == 6);
    assert(notices.length == UINT16_MAX && notices.attribute == 11);
    assert(!coffee_scale_disconnected_locked(0, 41, 0));
    // A dropped disconnect must still fence callbacks immediately. A
    // delayed disconnect for the previous generation cannot fence this one.
    accept_callback = false;
    coffee_radio_link_t disconnect = { .kind = COFFEE_RADIO_LINK_DISCONNECT, .generation = 41 };
    coffee_scale_queue_callback(&disconnect);
    assert(coffee_scale_link_locked().ready);
    disconnect.generation = 42;
    coffee_scale_queue_callback(&disconnect);
    assert(coffee_scale_link_locked().disconnecting);
    unsigned copied = copies;
    coffee_scale_receive(42, 0, 11, bytes, sizeof(bytes));
    assert(copies == copied);
}

static void recovery(void) {
    reconnect();
    scale_connect_as(7, 2);
    assert(coffee_scale_recover_locked(19, 10, true) == SCALE_RECOVERY_TERMINATE);
    assert(coffee_scale_recover_locked(19, 11, true) == SCALE_RECOVERY_WAIT);
    assert(coffee_scale_lifecycle_retry_deadline_locked() == UINT64_MAX);
    assert(coffee_scale_disconnected_locked(7, 2, 0));
    const uint64_t delays[] = {500000, 1500000, 30000000, 30000000};
    uint64_t time = 12;
    for (unsigned i = 0; i < 4; ++i) {
        assert(coffee_scale_recover_locked(19, time, true) == SCALE_RECOVERY_RETRY);
        time += delays[i];
        assert(coffee_scale_lifecycle_retry_deadline_locked() == time);
        assert(!coffee_scale_lifecycle_take_retry_locked(time - 1));
        assert(coffee_scale_lifecycle_take_retry_locked(time));
    }
    coffee_scale_lifecycle_fail_locked(COFFEE_SCALE_STAGE_HOST_SYNC, -1);
    assert(coffee_scale_recover_locked(19, time, true) == SCALE_RECOVERY_IGNORE);
}

int main(int argc, char **argv) {
    coffee_test_scale_queues(&copies, NULL);
    coffee_test_scale_enter();
    if (argc == 2) {
        if (!strcmp(argv[1], "probe")) probe();
        else if (!strcmp(argv[1], "mtu")) mtu();
        else if (!strcmp(argv[1], "fence")) fence();
        else if (!strcmp(argv[1], "recovery")) recovery();
        else return 1;
        return 0;
    }
    exact_peer_after_retry();
    manual_requests();
    disconnect_before_dequeue();
    callbacks();
    return 0;
}
