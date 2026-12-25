#pragma once
#include "telemetry_queue.hpp"
#include "replay_task.h"
extern "C" void coffee_telemetry_task(void *);
static replay_task_t telemetry;
enum { TELEMETRY_TURN = 1 };
extern "C" bool coffee_telemetry_test_wait() {
    return replay_park(&telemetry, TELEMETRY_TURN);
}
static void telemetry_turn() { replay_step(&telemetry, TELEMETRY_TURN); }

struct TelemetryQueue {
    TelemetryInput items[128];
    uint32_t first, count;
};
static TelemetryQueue inputs;
static TelemetryQueue *s_telemetry_queue;
static void *telemetry_worker;
static void run_reader() { coffee_telemetry_task(telemetry_worker); }
static uint32_t s_telemetry_startup, milestones, telemetry_waits, last_wait;

static int xQueueSend(TelemetryQueue *q, const void *item, int wait) {
    assert(!wait && q == &inputs);
    if (q->count == 128) return 0;
    q->items[(q->first + q->count++) % 128].copy(item);
    return pdTRUE;
}
static uint32_t uxQueueMessagesWaiting(TelemetryQueue *q) { return q->count; }
using TickType_t = uint32_t;
#define pdMS_TO_TICKS(ms) ((ms) / 10u)
static int xQueueReceive(TelemetryQueue *q, void *item, TickType_t wait) {
    last_wait = wait;
    if (!q->count) return 0;
    memcpy(item, &q->items[q->first], coffee_telemetry_item_bytes());
    q->first = (q->first + 1) % 128;
    --q->count;
    return pdTRUE;
}
static unsigned touch_milestones, panel_milestones;
extern "C" void coffee_startup_diagnostics_worker(const char *stage, const char *task,
        const char *status, const char *error) {
    if (!strcmp(task, "display")) {
        const char *names[] = {"display_task_enter", "display_canvas_ready", "shot_sound_ready"};
        assert(panel_milestones < 3 && !strcmp(stage, names[panel_milestones]));
        if (panel_milestones == 2) {
            assert(!strcmp(status, "degraded") && error && !strcmp(error, "speaker unavailable"));
        } else {
            assert(!error && !strcmp(status, panel_milestones ? "ok" : "enter"));
        }
        ++panel_milestones;
        return;
    }
    if (!strcmp(task, "touch")) {
        assert(!error && touch_milestones < 2);
        assert(!strcmp(stage, touch_milestones ? "touch_first_sample_returned" : "touch_task_enter"));
        assert(!strcmp(status, touch_milestones ? "ok" : "enter"));
        ++touch_milestones;
        return;
    }
    assert(!strcmp(task, "telemetry") && !error && milestones == s_telemetry_startup);
    assert(!strcmp(stage, milestones ? "telemetry_worker_ready" : "telemetry_task_enter"));
    assert(!strcmp(status, milestones ? "ok" : "enter"));
    ++milestones;
}
static void xSemaphoreGive(uint32_t &signals) {
    assert(signals < 2 && milestones == signals + 1);
    ++signals;
}
#include "data_plane_telemetry_wait.inc.hpp"
#undef pdMS_TO_TICKS
