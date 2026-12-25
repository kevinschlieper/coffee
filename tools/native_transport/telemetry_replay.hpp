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
static void *telemetry_worker;
static void run_reader() { coffee_telemetry_task(telemetry_worker); }
static uint32_t startup_signals, telemetry_waits, last_wait;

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
static void xSemaphoreGive(uint32_t *signals) {
    assert(signals == &startup_signals && *signals < 2);
    ++*signals;
}
namespace telemetry_port {
using SemaphoreHandle_t = uint32_t *;
using QueueHandle_t = TelemetryQueue *;
#include "data_plane_telemetry_queue.inc.hpp"
#include "data_plane_telemetry_wait.inc.hpp"
}
#undef pdMS_TO_TICKS
