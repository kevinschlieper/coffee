#include <pthread.h>
#include <assert.h>
#include <stdio.h>
#include <string.h>

#include "data_plane.h"
#include "builtin_protocol.h"
#include "coffee_profile_metrics.h"
#include "control_requests.h"
#include "brew_runtime.h"
#include "uart_history.h"
#include <stdlib.h>

typedef void *QueueHandle_t, *QueueSetHandle_t, *SemaphoreHandle_t, *TaskHandle_t, *EventGroupHandle_t;
#include "generated_commands.h"
#include "uart_worker.h"
#define COFFEE_PORT_MASK 3
#define COFFEE_FIRMWARE_REVISION "firmware"
#define COFFEE_TRANSPORT_REVISION "transport"
#define pdTRUE 1
#define portMAX_DELAY 0
#include "client_commands.h"
// Only driver state. Rust publishes and withdraws the handles.
static bool commands[2], groups[2], ports[2];
static coffee_control_core_t core;
static bool control_held, fail_control, tx_held[2];
static void *tx_mutex[2];
static void *control_mutex;
static bool locked, data_available = true;
extern const void *coffee_test_observations(void);
extern void coffee_observe_run(const void *, coffee_observation_run_t *);
static coffee_observation_run_t current_run(void) {
    coffee_observation_run_t current;
    coffee_observe_run(coffee_test_observations(), &current);
    return current;
}
static uint32_t active_run(void) {
    coffee_observation_run_t current = current_run();
    return current.run_active ? current.run_generation : 0;
}
#ifndef COFFEE_SHOT_REPLAY
static uint32_t resets, revokes, releases;
static coffee_brew_command_result_t reset_result = COFFEE_BREW_RESULT_OK;
#endif
static void state_lock(void) { assert(!locked); locked = true; }
static void state_unlock(void) { assert(locked); locked = false; }
static bool generated_command_running(void) {
    state_lock();
    bool result = coffee_client_running();
    state_unlock();
    return result;
}
// Exercise native sample ownership across the same VM handoff as the
// in-flight UART frame. Only PSRAM, task IDs and CPU counters are fake.
static uint32_t cpu_tasks[COFFEE_PROFILE_TASK_CAPACITY];
static unsigned cpu_allocations, cpu_samples;
void *coffee_cpu_allocate(uint32_t capacity) {
    assert(!locked && capacity == COFFEE_PROFILE_TASK_CAPACITY);
    return ++cpu_allocations == 1 ? NULL : cpu_tasks;
}
bool coffee_cpu_collect(void *rows, uint32_t capacity, coffee_cpu_report_t *report) {
    assert(!locked && rows == cpu_tasks && capacity == COFFEE_PROFILE_TASK_CAPACITY);
    report->sampled_at_us = UINT64_C(0x100000123);
    report->counter_valid = true;
    report->generation = ++cpu_samples;
    report->task_count = cpu_samples == 1 ? capacity + 1 : 3;
    cpu_tasks[0] = 100;
    cpu_tasks[1] = 0;
    cpu_tasks[2] = 300;
    return cpu_samples != 1;
}
uint32_t coffee_cpu_task_number(const void *rows, uint32_t index) {
    assert(!locked && rows == cpu_tasks && index < 3 && cpu_samples > 1);
    return cpu_tasks[index];
}

static void profile_before_detach(const char *id) {
    coffee_cpu_report_t sample = {0}, busy = {0};
    assert(!coffee_cpu_role(0, 100) && !coffee_cpu_role(COFFEE_PROFILE_ROLE_COUNT + 1, 100));
    assert(coffee_cpu_role(COFFEE_PROFILE_ROLE_WORKSPACE, 100));
    assert(coffee_cpu_role(COFFEE_PROFILE_ROLE_CONTROL, 0));
    assert(!coffee_cpu_snapshot(&sample) && !sample.busy && !sample.complete);
    assert(coffee_cpu_snapshot(&sample) == cpu_tasks && !sample.complete &&
           sample.task_count > COFFEE_PROFILE_TASK_CAPACITY);
    coffee_cpu_release();
    assert(coffee_cpu_snapshot(&sample) == cpu_tasks && sample.complete);
    assert(sample.task_count == 3 && sample.roles[0] == COFFEE_PROFILE_ROLE_WORKSPACE &&
           sample.roles[1] == COFFEE_PROFILE_ROLE_CONTROL && !sample.roles[2] &&
           sample.generation == 2 && sample.counter_valid &&
           sample.sampled_at_us == UINT64_C(0x100000123) && !strcmp(sample.runtime_id, id));
    assert(coffee_cpu_role(COFFEE_PROFILE_ROLE_WORKSPACE, 300));
    assert(!coffee_cpu_snapshot(&busy) && busy.busy && cpu_samples == 2);
    assert(!sample.roles[2]);
    // Interrupt boxing. VM teardown must retire the loan and role IDs.
}
static void profile_after_attach(const char *id) {
    coffee_cpu_report_t sample = {0};
    assert(coffee_cpu_snapshot(&sample) == cpu_tasks && sample.complete);
    assert(!strcmp(sample.runtime_id, id) && cpu_allocations == 2 && cpu_samples == 3);
    assert(!sample.roles[0] && !sample.roles[1] && !sample.roles[2]);
    coffee_cpu_release();
}
static bool history_locked;
void coffee_history_lock(bool enter) {
    assert(!locked && history_locked != enter);
    history_locked = enter;
}
void *coffee_history_allocate(size_t size) {
    assert(!history_locked && size == 9736);
    return calloc(1, size);
}
void coffee_history_free(void *p) { assert(!history_locked); free(p); }
int32_t coffee_capture_read_pref(const char *space, uint8_t *enabled) {
    assert(!strcmp(space, "coffee_capture") || !strcmp(space, "coffee_flow_dbg"));
    assert(!history_locked);
    *enabled = 0;
    return 0;
}
int32_t coffee_capture_write_pref(const char *space, uint8_t enabled) {
    assert(!strcmp(space, "coffee_capture") || !strcmp(space, "coffee_flow_dbg"));
    assert(!history_locked && enabled <= 1);
    return 0;
}
#ifndef COFFEE_SHOT_REPLAY
static bool data_locked;
void *coffee_capture_allocate(size_t size) {
    assert(!data_locked && !history_locked);
    return calloc(1, size);
}
void coffee_capture_free(void *p) { assert(!data_locked); free(p); }
void coffee_slot_lock(bool enter) {
    assert(!history_locked && data_locked != enter);
    data_locked = enter;
}
uint64_t coffee_slot_clock(void) { assert(data_locked); return 1000; }
bool coffee_capture_send(const coffee_capture_record_t *record, bool *sent, uint32_t *depth) {
    (void)sent;
    (void)depth;
    assert(!data_locked && !history_locked && record->sequence == coffee_uart_capture_cutoff());
    return false;
}
#endif
static void observe_byte(void) {
    const uint8_t byte = 0x80;
    coffee_uart_record(0, COFFEE_ORIGIN_MIRRORED, &byte, 1, 1, 100, 120, 0,
                       true, true, COFFEE_CAPTURE_COMPLETE);
}
#ifdef COFFEE_SHOT_REPLAY
extern bool replay_lose_next_control_lock(void);
void replay_control_storage(coffee_control_core_t *storage) {
    assert(!control_held);
    control_mutex = storage;
    coffee_test_control_install(storage, control_mutex);
}
#endif
static int xSemaphoreTake(void *lock, int delay) {
    if (lock == control_mutex) {
        assert(lock && !locked && !control_held && delay == portMAX_DELAY);
        if (fail_control) return 0;
#ifdef COFFEE_SHOT_REPLAY
        if (replay_lose_next_control_lock()) return 0;
#endif
        control_held = true;
    } else {
        const unsigned port = lock == tx_mutex[1];
        assert(lock == tx_mutex[port] && delay > 0 && !locked && !tx_held[port]);
        tx_held[port] = true;
    }
    return lock != NULL;
}
static int xSemaphoreGive(void *lock) {
    assert(lock);
    if (lock == control_mutex) {
        assert(!locked && control_held);
        control_held = false;
    } else {
        const unsigned port = lock == tx_mutex[1];
        assert(lock == tx_mutex[port] && tx_held[port]);
        tx_held[port] = false;
    }
    return pdTRUE;
}
#define pdMS_TO_TICKS(t) (t)
#ifdef COFFEE_SHOT_REPLAY
// The first wait crosses tick wrap. The second exhausts its budget.
static unsigned tick_read;
uint32_t coffee_uart_tick_count(void) {
    static const uint32_t samples[] = {UINT32_MAX - 16, 8, 10, 527};
    return samples[tick_read++ % 4];
}
bool coffee_uart_wait_tx(unsigned port, uint32_t ticks) {
    assert(!locked && port < 2 && tx_held[port]);
    assert(ticks == (port == 0 ? 475 : 0));
    return true;
}
#endif
extern bool coffee_test_prime_claim(uint32_t, uint32_t *);
static void vTaskDelay(int ticks) { assert(ticks == 1); }
#ifdef COFFEE_SHOT_REPLAY
extern int64_t esp_timer_get_time(void);
#else
void coffee_slot_free(uint8_t *block) { (void)block; assert(false); }
static int64_t esp_timer_get_time(void) { return 1000; }
uint64_t coffee_brew_tick(void) { return (uint64_t)esp_timer_get_time(); }
#endif
static unsigned submissions;
static enum { QUEUE_FULL, COMPLETE_ON_SEND, DELAY_RETURN } send_mode;
static void deliver_command(const coffee_uart_transfer_t *item);
static int xQueueSend(void *queue, const coffee_uart_transfer_t *item, int wait) {
    assert(queue && item->length && !locked && !wait);
    assert(item->direction<2 && queue == &commands[item->direction] && commands[item->direction]);
    assert(item->run_generation == 7);
    ++submissions;
    if (send_mode != QUEUE_FULL) {
        deliver_command(item);
        return pdTRUE;
    }
    return 0; // Simulate a full queue so the owner must unwind its reservation.
}
static unsigned wake_stops;
extern int32_t coffee_flow_restore(void);
extern bool coffee_identity_matches_locked(const char *);
#ifdef COFFEE_SHOT_REPLAY
bool replay_storage_available(void) {
#else
bool coffee_data_plane_start(void) {
#endif
    // Installing the ID is insufficient to admit a generated command.
    assert(!locked && !generated_command_running());
    return data_available;
}
#ifndef COFFEE_SHOT_REPLAY
void coffee_data_plane_pump_strength_startup_notify(void) {}
void coffee_data_plane_release_pump_control(void) { releases++; }
#endif
#ifndef COFFEE_SHOT_REPLAY
static bool stop_during_begin;
void coffee_brew_enter(void) {
    assert(!locked);
    coffee_slot_lock(true);
}
void coffee_brew_leave(void) {
    coffee_slot_lock(false);
    // A real supervisor stop can intervene immediately after publication.
    if (stop_during_begin) {
        stop_during_begin = false;
        state_lock();
        assert(coffee_uart_run_stop_locked(7) == 8);
        state_unlock();
    }
}
void coffee_wake_give(void *handle) { (void)handle; assert(false); }
#endif
#ifndef COFFEE_SHOT_REPLAY
static bool fail_create;
bool coffee_brew_runtime_start(bool *task_create_failed) {
    assert(!locked && !generated_command_running());
    *task_create_failed = fail_create;
    return !fail_create;
}
void coffee_brew_runtime_revoke(const char *id, const char *reason, const char *source) {
    assert((!strcmp(id, "old") || !strcmp(id, "new")) && reason && source);
    assert(!locked);
    if (!strcmp(source, "coffee_uart.mark_worker_fault")) {
        assert(!strcmp(id, "old") && !strcmp(reason, "uart_worker_fault_17"));
    } else {
        assert(!strcmp(reason, "runtime_soft_reset") &&
               !strcmp(source, "coffee_uart.native_soft_reset_cleanup"));
    }
    revokes++;
}
coffee_brew_command_result_t coffee_brew_runtime_command(
        const coffee_brew_command_t *command, uint32_t wait, coffee_brew_status_t *status,
        coffee_brew_revocation_t *revocation) {
    assert(!revocation);
    assert(command->kind == COFFEE_BREW_CMD_RESET && wait == COFFEE_BREW_COMMAND_WAIT_MS && !status);
    assert(!locked && !generated_command_running());
    resets++;
    return reset_result;
}

#endif
static unsigned owner_stops, launches;
static unsigned retries;
static void xTaskNotifyGive(void *task) {
    assert(!locked && task == &launches);
    ++retries;
}
#include "owner.h"
#include "coffee_uart_command_native.inc.h"
#include "profile_fixture.h"
const char coffee_firmware_version[] = REPLAY_FIRMWARE_STAMP;
#include "coffee_machine_session.inc.h"

enum { COFFEE_SUPERVISOR_STACK_BYTES = 4096, MALLOC_CAP_SPIRAM = 1, MALLOC_CAP_8BIT = 2,
       ESP_TASKD_EVENT_PRIO = 20, tskNO_AFFINITY = -1, pdPASS = 1 };
#include "test_uart_boot.h"

#include "uart_scheduler.h"

static const char first[65] = "a", second[65] = "b", profile[65] = PROFILE_REVISION;
static char other[65] = PROFILE_REVISION;
#ifdef COFFEE_SHOT_REPLAY
// This isolated cleaning test and the complete boot run in different
// processes. Open a real control owner for the cleaning transition.
void replay_begin_cleaning_session(void) {
    replay_control_storage(&core);
    coffee_control_core_init(&core);
    const char id[64] = "clean";
    bool wake = false;
    assert(coffee_control_admit(&core, coffee_test_control_ledger(&core), id, first,
        profile, 17, esp_timer_get_time(), 60000, true, &wake) && !wake);
    assert(coffee_test_control_sync());
}
void replay_end_cleaning_session(void) {
    // The following intact stock frame must no longer carry a stop pulse.
    const coffee_builtin_frame_descriptor_t *frame =
        coffee_builtin_frame_descriptor(COFFEE_BUILTIN_FRAME_GICAR_REPLY);
    const coffee_builtin_signal_descriptor_t *button =
        coffee_builtin_signal_descriptor(COFFEE_BUILTIN_SIGNAL_BREW_BUTTON);
    coffee_control_event_t event = {0};
    uint64_t now = esp_timer_get_time();
    for (unsigned i=0; i<frame->length; ++i) {
        const uint8_t byte = !i ? frame->header : i==frame->checksum_offset ? 1 : 0;
        bool consumed = false;
        bool ready = coffee_control_feed_byte(&core, COFFEE_DIR_GICAR_TO_LCC,
            byte, now++, &event, &consumed);
        assert(consumed && ready == (i+1 == frame->length));
    }
    assert(!event.service_action && !event.service_owner_count);
    assert(!(event.output[button->offset] & button->mask));
    assert(coffee_control_close(&core, "clean") == COFFEE_CONTROL_OK);
    assert(coffee_test_control_sync());
    replay_control_storage(NULL);
}

void replay_retry_pair(void) {
    const uint32_t previous = active_run();
    assert(previous);
    replay_step(&supervisor, OWNER_RETRY);
    assert(!active_run() && coffee_client_retry(first, profile));
    replay_step(&supervisor, OWNER_RUNNING);
    assert(active_run() == previous + 1 && generated_command_running());
}

void replay_client_begin(void) {
#else
static void replay_client_begin(void) {
#endif
    coffee_uart_request_stop();
    assert(!owner_stops);
    assert(coffee_machine_attach(first, profile) == MACHINE_BOOT_FAILED);
    assert(coffee_machine_detach());
    // FreeRTOS may write an output handle even when creation fails.
    // Neither attachment nor a stop may reach this rejected task.
    no_task = true;
    coffee_machine_boot();
    assert(!reserved && launches == 1);
    assert(coffee_machine_attach(first, profile) == MACHINE_BOOT_FAILED);
    coffee_uart_request_stop();
    assert(!owner_stops);
    no_task = false;
    coffee_machine_boot();
    assert(reserved == COFFEE_PORT_MASK && launches == 2);
    assert(coffee_test_control_ledger(&core) && boot_mutexes == 3);
    control_mutex = &boot_locks[0];
    tx_mutex[0] = &boot_locks[1];
    tx_mutex[1] = &boot_locks[2];
    assert(coffee_control_reset());
    state_lock();
    for (unsigned i = 1; i <= 4; ++i)
        assert(coffee_uart_run_reset_locked() == i);
    state_unlock();
    coffee_uart_request_stop();
    coffee_uart_request_stop();
    assert(owner_stops == 1);
    assert(!coffee_uart_commit_run() && !active_run() && !generated_command_running());
    // A failed control reset must not install a queue or grant a lease.
    // Previously the supervisor ignored RESET's result and went on to start.
    fail_control = true;
    replay_start(&supervisor, run_supervisor, OWNER_RETRY);
    coffee_lifecycle_t view;
    state_lock();
    coffee_uart_lifecycle_locked(&view);
    assert(coffee_uart_run_generation_locked() == 4);
    state_unlock();
    assert(view.state == COFFEE_STATE_FAULT && view.last_error == COFFEE_ERR_BUSY);
    assert(!view.installed_mask && !view.worker_mask && !granted && !started);
    fail_control = false;

    // Cancel after the second grant but before commit. No start wake
    // should escape and no owner event is needed to join the two leases.
    cancel_grant = true;
    replay_step(&supervisor, OWNER_RETRY);
    assert(granted == 2 && !started && !active_run());
#ifdef COFFEE_SHOT_REPLAY
    assert(tick_read == 4 && !tx_held[0] && !tx_held[1]);
#endif
    replay_step(&supervisor, OWNER_RUNNING);
    assert(granted == 4 && started == 1);
    assert(!active_run() && !generated_command_running());
    for (unsigned i = 0; i < 50; ++i) observe_byte();
    // A well-formed revision that differs only in the final nibble must
    // neither attach nor authorize a later retry or control session.
    other[63] = profile[63] == '0' ? '1' : '0';
    assert(coffee_machine_attach(first, other) == MACHINE_PROFILE_MISMATCH);
    data_available = false;
    assert(coffee_machine_attach(first, profile) == MACHINE_START_FAILED && !active_run());
    assert(!generated_command_running() && !coffee_identity_matches_locked(first));
#ifdef COFFEE_SHOT_REPLAY
    // Retry once with both optional rows present. A failed launch
    // must release the complete reservation and revoke this client.
    assert(coffee_machine_attach(first, profile) == MACHINE_START_FAILED && !active_run());
    assert(!generated_command_running() && !coffee_identity_matches_locked(first));
#endif
    data_available = true;
    assert(coffee_machine_attach(first, profile) == MACHINE_ATTACHED && current_run().capture_sequence_cutoff == 50);
    assert(coffee_identity_matches_locked(first));
    assert(!coffee_client_retry(first, profile));
    // A real owner fault revokes the first pair before a client can retry.
    replay_step(&supervisor, OWNER_RETRY);
    assert(!active_run() && !generated_command_running());
    assert(!coffee_client_retry(second, profile) && !coffee_client_retry(first, other));
    assert(coffee_client_retry(first, profile) && retries == 1);
    replay_step(&supervisor, OWNER_RUNNING);
    assert(active_run() == 7 && generated_command_running());
}

#include "uart_replay.h"
static struct {
    uint32_t armed, epoch, boundary;
    coffee_command_receipt_t command;
} pending;

static void change_client(void) {
    const uint32_t boundary = pending.boundary;
    coffee_command_receipt_t receipt = pending.command;
    const uint8_t bytes[] = {0x80};
#ifdef COFFEE_SHOT_REPLAY
    const uint32_t armed = pending.armed, epoch = pending.epoch;
    coffee_brew_status_t status;
#endif
    profile_before_detach(first);
    assert(coffee_identity_matches_locked(first));
    assert(coffee_machine_detach());
    coffee_lifecycle_t live;
    char detached[65];
    uint8_t queued[2];
    coffee_uart_traffic_t counts;
    assert(!coffee_client_snapshot(&live, &counts, queued, detached));
    assert(!detached[0] && live.state == COFFEE_STATE_RUNNING && !queued[0] && !queued[1]);
    assert(!coffee_identity_matches_locked(first));
    assert(!active_run());
#ifdef COFFEE_SHOT_REPLAY
    coffee_brew_revocation_t revoked;
    coffee_brew_runtime_snapshot(&status, &revoked);
    assert(revoked.count == 1 && revoked.epoch == epoch &&
           !strcmp(revoked.session_id, "old") && !strcmp(revoked.reason, "runtime_soft_reset"));
    assert(coffee_brew_runtime_epoch() == epoch + 1);
    assert(status.command_id != armed && status.command_id &&
           !status.command_result && !status.configured && !status.armed &&
           !status.management_busy && !strcmp(status.reason, "awaiting_configuration"));
#else
    assert(revokes == 1 && resets == 1 && releases == 1);
#endif
    assert(!coffee_control_authority(&core).session_active && !coffee_control_session_matches(&core, "old"));
    assert(!coffee_control_direction_enabled(&core, COFFEE_DIR_GICAR_TO_LCC));
    assert(coffee_control_owned_mask() == 1); // Partial LCC frame only.
    assert(receipt.id);
    coffee_command_read(receipt.id, &receipt);
    assert(receipt.state == 0);
    assert(coffee_command_submit(0, bytes, 1, &receipt) == COFFEE_ISSUE_OFFLINE);
#ifdef COFFEE_SHOT_REPLAY
    extern void replay_between_clients(void);
    replay_between_clients();
#endif
    // The new client may attach before the remaining stock bytes arrive.
    assert(coffee_machine_attach(second, profile) == MACHINE_ATTACHED);
    assert(coffee_client_snapshot(&live, NULL, NULL, NULL));
    assert(live.state == COFFEE_STATE_RUNNING && !detached[0]);
    profile_after_attach(second);
    assert(coffee_command_drain(0) == COFFEE_ISSUE_WAIT);
    replay_stop(&sender);
    assert(late_reply.id == delayed_id && !late_reply.state);
    assert(coffee_command_drain(0) == COFFEE_ISSUE_DONE);
    assert(coffee_identity_matches_locked(second));
    assert(active_run() == 7 && current_run().capture_sequence_cutoff == boundary && coffee_control_owned_mask() == 1);
}

#ifdef COFFEE_SHOT_REPLAY
int replay_client_handoff(void) {
    coffee_brew_command_t configure = { .kind = COFFEE_BREW_CMD_CONFIGURE };
    configure.config.target_temperature_c = 93.0f;
    configure.config.flow_ml_s = 1.0f;
    coffee_brew_status_t status;
    assert(coffee_brew_runtime_command(&configure, COFFEE_BREW_COMMAND_WAIT_MS, &status, NULL)
           == COFFEE_BREW_RESULT_OK);
    assert(status.configured && !status.armed && status.command_id);
    const uint32_t configured = status.command_id;
#else
int main(void) {
    replay_client_begin();
#endif
#ifdef COFFEE_SHOT_REPLAY
    assert(coffee_uart_capture_cutoff() == 56);
#else
    observe_byte();
#endif
    const uint32_t before_commands = coffee_uart_capture_cutoff();
    assert(coffee_machine_attach(first, profile) == MACHINE_ATTACHED && current_run().capture_sequence_cutoff == 50);
    assert(coffee_machine_attach(second, profile) == MACHINE_PROFILE_MISMATCH);
    coffee_command_receipt_t receipt;
    const coffee_builtin_frame_descriptor_t *frame = coffee_builtin_frame_descriptor(
        COFFEE_BUILTIN_FRAME_LCC_COMMAND);
    // Both generated writes are real frames. A truncated command would
    // be a heater observation loss and correctly mark the shot incomplete.
    uint8_t bytes[] = {COFFEE_BUILTIN_FRAME_LCC_COMMAND_HEADER, 0, 0, 0, 0};
    bytes[frame->checksum_offset] = coffee_protocol_checksum(bytes, frame->checksum_start,
        frame->checksum_end, frame->checksum_mask);
    uint8_t oversize[COFFEE_TRANSPORT_CHUNK_BYTES + 1] = {0};
    assert(coffee_command_submit(0, NULL, 1, &receipt) == COFFEE_ISSUE_INVALID);
    assert(coffee_command_submit(2, bytes, 1, &receipt) == COFFEE_ISSUE_INVALID);
    assert(coffee_command_submit(0, bytes, 0, &receipt) == COFFEE_ISSUE_INVALID);
    assert(coffee_command_submit(0, oversize, sizeof(oversize), &receipt) == COFFEE_ISSUE_INVALID);
    assert(coffee_command_submit(256, bytes, 1, &receipt) == COFFEE_ISSUE_INVALID);
    // Both queues must be installed before the running view is published.
    assert(!submissions);
    // One claimant cannot release another's barrier. A failed operation
    // spanning both directions must leave both counts untouched.
    assert(coffee_command_claim(3, true));
    assert(coffee_command_claim(1, true));
    assert(coffee_command_claim(3, false));
    assert(coffee_command_submit(0, bytes, 1, &receipt) == COFFEE_ISSUE_OWNED);
    assert(coffee_command_submit(1, oversize, COFFEE_TRANSPORT_CHUNK_BYTES, &receipt)
           == COFFEE_ISSUE_ACCEPTED);
    for (unsigned i = 1; i < UINT8_MAX; ++i) assert(coffee_command_claim(1, true));
    assert(!coffee_command_claim(3, true));
    assert(!coffee_command_claim(3, false));
    assert(coffee_command_submit(1, bytes, 1, &receipt) == COFFEE_ISSUE_ACCEPTED);
    for (unsigned i = 1; i < UINT8_MAX; ++i) assert(coffee_command_claim(1, false));
    assert(coffee_command_submit(0, bytes, 1, &receipt) == COFFEE_ISSUE_OWNED);
    assert(coffee_command_claim(1, false));
    assert(!coffee_command_claim(1, false));
    assert(coffee_command_submit(0, bytes, 1, &receipt) == COFFEE_ISSUE_ACCEPTED);
    assert(submissions == 3 && receipt.id && receipt.error == COFFEE_ERR_BUSY);
    assert(coffee_commands_settled(3));
    // The global capacity can fill before the other queue receives any
    // work. Rejection there needs a receipt but must not touch the driver.
    uint32_t reservations[COFFEE_ISSUE_LIMIT];
    for (unsigned i = 0; i < COFFEE_ISSUE_LIMIT; ++i) {
        assert(coffee_command_begin(1, 1, 100, true, false, &reservations[i], &receipt)
            == COFFEE_ISSUE_ACCEPTED);
        assert(reservations[i]);
    }
    const uint32_t previous = receipt.id;
    assert(coffee_command_submit(0, bytes, 1, &receipt) == COFFEE_ISSUE_ACCEPTED);
    assert(receipt.id && receipt.id != previous && receipt.error == COFFEE_ERR_BUSY);
    coffee_lifecycle_t run_view;
    coffee_uart_traffic_t counters;
    uint8_t waiting[2];
    char id[65];
    assert(coffee_client_snapshot(&run_view, &counters, waiting, id));
    assert(run_view.state == COFFEE_STATE_RUNNING && !strcmp(id, first));
    assert(!waiting[0] && waiting[1] == COFFEE_ISSUE_LIMIT && !counters.worker_errors);
    assert(submissions == 3 && !coffee_commands_settled(3) && coffee_commands_settled(1));
    coffee_command_receipt_t failed;
    for (unsigned i = 0; i < COFFEE_ISSUE_LIMIT; ++i) {
        coffee_command_submitted(reservations[i], false, &failed);
        assert(failed.error == COFFEE_ERR_BUSY);
    }
    assert(coffee_commands_settled(3));
    // A new command preempts an active startup lease. The worker can
    // finish before send returns, but that cannot retire the reservation.
    uint32_t priming=0;
    assert(coffee_test_prime_claim(100000,&priming));
    assert(priming && coffee_control_owned_mask()==1);
    memcpy(expected_command, bytes, sizeof(bytes));
    send_mode = COMPLETE_ON_SEND;
    assert(coffee_command_submit(0,bytes,sizeof(bytes),&receipt)==COFFEE_ISSUE_ACCEPTED);
    send_mode = QUEUE_FULL;
    assert(receipt.id && receipt.state==2 && !receipt.error && receipt.enqueued==sizeof(bytes));
    assert(!coffee_control_authority(&core).prime_held && !coffee_control_owned_mask());
    assert(coffee_command_drain(0)==COFFEE_ISSUE_DONE);
    // A worker can retire the command while the sender is still returning
    // from xQueueSend. Keep the queue alive across the client exchange.
    send_mode = DELAY_RETURN;
    replay_start(&sender, submit_and_wait, SEND_BLOCKED);
    send_mode = QUEUE_FULL;
    assert(delayed_id && coffee_command_drain(0) == COFFEE_ISSUE_WAIT);
    const uint32_t boundary = coffee_uart_capture_cutoff();
    assert(boundary == before_commands + 2);
    const uint64_t now = esp_timer_get_time();
    static const char old[64] = "old", invalid[64] = "bad/id", next[64] = "new";
    coffee_uart_control_open_input_t open = {
        .session_id = invalid, .runtime_id = first, .profile_revision = profile, .lease_ms = 10000,
#ifdef COFFEE_SHOT_REPLAY
        .service_session = true,
#endif
    };
    coffee_uart_control_open_result_t opened = {0};
    assert(coffee_uart_control_open_native(&open, &opened) == COFFEE_UART_CONTROL_NATIVE_INVALID_SESSION_ID);
    open.session_id = old;
    open.profile_revision = other;
    assert(coffee_uart_control_open_native(&open, &opened) == COFFEE_UART_CONTROL_NATIVE_IDENTITY);
    open.profile_revision = profile;
    open.lease_ms = 9;
    assert(coffee_uart_control_open_native(&open, &opened) == COFFEE_UART_CONTROL_NATIVE_OPEN_REJECTED);
    assert(!coffee_control_authority(&core).session_active && !coffee_test_control_ledger(&core)->session_id[0]);
    open.lease_ms = 10000;
    assert(coffee_uart_control_open_native(&open, &opened) == COFFEE_UART_CONTROL_NATIVE_OK);
    assert(opened.run_generation == 7 && !strcmp(coffee_test_control_ledger(&core)->session_id, old));
    open.session_id = next;
    assert(coffee_uart_control_open_native(&open, &opened) == COFFEE_UART_CONTROL_NATIVE_OPEN_REJECTED);
    assert(coffee_control_session_matches(&core, old) && !strcmp(coffee_test_control_ledger(&core)->session_id, old));
    open.session_id = old;
    coffee_control_plan_t plan = {0};
    plan.enabled[0] = true;
    coffee_control_descriptor_t *d = &plan.descriptors[0];
    d->length = frame->length;
    d->header = frame->header;
    d->checksum_start = frame->checksum_start;
    d->checksum_end = frame->checksum_end;
    d->checksum_offset = frame->checksum_offset;
    d->checksum_mask = frame->checksum_mask;
    d->hold_us = frame->hold_us;
    memcpy(d->editable_mask, frame->editable_mask, frame->length);
#ifndef COFFEE_SHOT_REPLAY
    assert(coffee_control_publish(&core, "old", &plan, 0, now, NULL) == COFFEE_CONTROL_OK);
#else
    const uint8_t masks[2][64] = {{0, 0, 8}, {0}};
    assert(coffee_control_service_claim(&core, "old", 17, plan.enabled,
        plan.descriptors, masks, now, 500) == COFFEE_CONTROL_OK);
    const coffee_brew_command_t arm = {
        .kind = COFFEE_BREW_CMD_ARM, .owner_id = COFFEE_BREW_OWNER_ID, .session_id = "old",
    };
    coffee_brew_revocation_t at_arm = {.count = UINT32_MAX};
    const int result = coffee_brew_runtime_command(&arm, COFFEE_BREW_COMMAND_WAIT_MS,
                                                  &status, &at_arm);
    assert(at_arm.count == 0);
    if (result) fprintf(stderr, "arm result=%d command=%d reason=%s\n", result, status.command_result, status.reason);
    assert(result == COFFEE_BREW_RESULT_OK);
    assert(status.armed && status.command_id != configured);
    assert(coffee_control_direction_enabled(&core, COFFEE_DIR_GICAR_TO_LCC));
    const uint32_t armed = status.command_id;
    const uint32_t epoch = coffee_brew_runtime_epoch();
#endif
    // A detach racing with a replacement session must not erase its ID.
    assert(!coffee_control_detach(&core, coffee_test_control_ledger(&core)));
    assert(coffee_control_session_matches(&core, "old"));
#ifndef COFFEE_SHOT_REPLAY
    // A queued preinfusion stop would otherwise edit a future Gicar frame
    // independently of the already closed session.
    assert(coffee_control_preinfusion_stop_request(&core, "shot", 3, 1000)
           == COFFEE_CONTROL_OK);
#endif
    assert(coffee_test_control_sync());
    assert(coffee_command_submit(0, bytes, 1, &receipt) == COFFEE_ISSUE_OWNED);
    uint8_t original[5] = {d->header, 1, 2, 3, 0};
    original[4] = coffee_protocol_checksum(original, d->checksum_start,
                                            d->checksum_end, d->checksum_mask);
    pending.boundary = boundary;
    pending.command = receipt;
#ifdef COFFEE_SHOT_REPLAY
    pending.armed = armed;
    pending.epoch = epoch;
#endif
    transfer_frame(0, original, sizeof(original), now, change_client);
#ifdef COFFEE_SHOT_REPLAY
    // The arm reply can be boxed after the old session has been revoked.
    // It must still be the original pair from before the mid-frame reset.
    assert(status.command_id == armed && status.armed && at_arm.count == 0);
#endif
    assert(coffee_machine_attach(second, profile) == MACHINE_ATTACHED);
    assert(active_run() == 7 && current_run().capture_sequence_cutoff == boundary && generated_command_running());
    assert(coffee_control_close(&core, "old") == COFFEE_CONTROL_ERR_SESSION);
    open.service_session = false;
    open.runtime_id = second;
    assert(coffee_uart_control_open_native(&open, &opened) == COFFEE_UART_CONTROL_NATIVE_IDENTITY);
    open.session_id = next;
    open.runtime_id = first;
    assert(coffee_uart_control_open_native(&open, &opened) == COFFEE_UART_CONTROL_NATIVE_IDENTITY);
    open.runtime_id = second;
    assert(coffee_uart_control_open_native(&open, &opened) == COFFEE_UART_CONTROL_NATIVE_OK);
    assert(opened.run_generation == 7 && !strcmp(coffee_test_control_ledger(&core)->session_id, next));
#ifndef COFFEE_SHOT_REPLAY
    // A timed-out reset cannot grant a new client or clear the request
    // ledger. Retry with no brew worker must still release pump authority.
    reset_result = COFFEE_BREW_RESULT_TIMEOUT;
    assert(!coffee_machine_detach());
    assert(!generated_command_running() && !active_run() && releases == 1);
    assert(coffee_machine_attach(first, profile) == MACHINE_PROFILE_MISMATCH);
    assert(!strcmp(coffee_test_control_ledger(&core)->session_id, next));
    reset_result = COFFEE_BREW_RESULT_UNAVAILABLE;
    assert(coffee_machine_detach() && releases == 2 && resets == 3);
    assert(!coffee_test_control_ledger(&core)->session_id[0]);
    fail_create = true;
    assert(coffee_machine_attach(first, profile) == MACHINE_ATTACHED_BREW_CREATE_FAILED);
    assert(generated_command_running() && coffee_identity_matches_locked(first));
    assert(coffee_machine_attach(first, profile) == MACHINE_ATTACHED);
    // Installed workspace survives UART retry. A fault during the stop
    // input publication invalidates that run before workers are released.
    state_lock();
    assert(coffee_uart_run_stop_locked(0) == 7);
    assert(coffee_uart_run_reset_locked() == 8);
    state_unlock();
    stop_during_begin = true;
    assert(coffee_uart_commit_run() && !active_run() && !generated_command_running());
    state_lock();
    assert(coffee_uart_run_fault_locked() == 7);
    assert(coffee_uart_run_reset_locked() == 9);
    state_unlock();
    assert(coffee_uart_commit_run() && active_run() == 9 && generated_command_running());
    open.session_id = old;
    open.runtime_id = first;
    assert(coffee_uart_control_open_native(&open, &opened) == COFFEE_UART_CONTROL_NATIVE_OK);
    assert(opened.run_generation == 9);
    const unsigned before_fault = revokes;
    coffee_uart_stop_workers(17);
    assert(wake_stops == 1 && !active_run() && !generated_command_running());
    assert(!coffee_control_authority(&core).session_active && revokes == before_fault + 1);
    replay_supervisor_end();
#endif
    return 0;
}
