#include "coffee_text.h"
#include "brew_runtime.h"

#include "brew_owner.h"
#include "data_plane.h"

#include <math.h>
#include <stdio.h>
#include <string.h>

#ifdef COFFEE_BREW_RUNTIME_HOST_TEST
#include "brew_runtime_host_port.h"
#else
#include "esp_heap_caps.h"
#include "esp_task.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "freertos/task.h"
#endif

#define BREW_TASK_STACK_BYTES 4096U
#define BREW_TASK_PERIOD_MS 200U

_Static_assert(sizeof(TickType_t) == sizeof(uint32_t), "brew clock width");

// Only platform handles live here. The worker and management binding
// exchange bounded command and status copies under this identity lock.
static TaskHandle_t s_task;
static SemaphoreHandle_t s_management_mutex;
static portMUX_TYPE s_identity_mux = portMUX_INITIALIZER_UNLOCKED;
void coffee_mail_enter(void) { portENTER_CRITICAL(&s_identity_mux); }
void coffee_mail_leave(void) { portEXIT_CRITICAL(&s_identity_mux); }

void *coffee_brew_take(TickType_t *wake) {
    *wake = xTaskGetTickCount();
    return coffee_boot_take_brew();
}

uint64_t coffee_brew_tick(void) {
    return (uint64_t)esp_timer_get_time();
}

bool coffee_brew_wait(TickType_t *wake) {
    vTaskDelayUntil(wake, pdMS_TO_TICKS(BREW_TASK_PERIOD_MS));
#ifdef COFFEE_BREW_RUNTIME_HOST_TEST
    return coffee_brew_test_resume();
#else
    return true;
#endif
}

#include "brew_runtime_api.inc.h"
#if defined(COFFEE_BREW_RUNTIME_HOST_TEST) && !defined(COFFEE_SHOT_REPLAY)
#include "brew_thermal.h"
#include "brew_runtime_host_test.inc.h"
#endif
