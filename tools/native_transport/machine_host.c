// Deterministic FreeRTOS port for the integrated machine replay. Each
// blocking wait on a command receipt gives the actual brew task one turn.
#include "replay_task.h"
#include "brew_runtime_host_port.h"
#include <assert.h>
#include <stdlib.h>

static void *events;
static void (*worker)(void *);
static bool taken;

void *heap_caps_calloc(size_t count, size_t bytes, int capabilities) {
    assert(capabilities == (MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT));
    return calloc(count, bytes);
}
void heap_caps_free(void *memory) { free(memory); }
SemaphoreHandle_t xSemaphoreCreateMutex(void) { return &taken; }
void vSemaphoreDelete(SemaphoreHandle_t mutex) { assert(mutex == &taken && !taken); }
BaseType_t xSemaphoreTake(SemaphoreHandle_t mutex, TickType_t ticks) {
    assert(mutex == &taken && !taken && ticks);
    taken = true;
    return pdTRUE;
}
BaseType_t xSemaphoreGive(SemaphoreHandle_t mutex) {
    assert(mutex == &taken && taken);
    taken = false;
    return pdTRUE;
}
BaseType_t xTaskCreatePinnedToCore(void (*entry)(void *), const char *name,
        uint32_t bytes, void *arg, uint32_t priority, TaskHandle_t *task, int core) {
    assert(!worker && entry && name && bytes && arg && priority && core == tskNO_AFFINITY);
    worker = entry;
    events = arg;
    *task = &worker;
    return pdPASS;
}
TickType_t xTaskGetTickCount(void) { return esp_timer_get_time() / 1000; }
void vTaskDelayUntil(TickType_t *wake, TickType_t ticks) { *wake += ticks; }
static replay_task_t brew;
static bool started;
enum { PERIOD = 1 };
static void run_brew(void) { worker(events); }
bool coffee_brew_test_resume(void) { return replay_park(&brew, PERIOD); }
void replay_brew_period(void) {
    assert(worker);
    if (!started) {
        started = true;
        replay_start(&brew, run_brew, PERIOD);
    } else {
        replay_step(&brew, PERIOD);
    }
}
void replay_brew_end(void) {
    if (started) replay_stop(&brew);
}
void vTaskDelay(TickType_t ticks) {
    assert(taken && ticks);
    replay_brew_period();
}
