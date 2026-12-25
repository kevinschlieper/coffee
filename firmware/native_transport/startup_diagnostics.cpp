// ESP-IDF operations for the Rust startup journal.
#include "startup_diagnostics.h"

#ifdef COFFEE_STARTUP_DIAGNOSTICS_TESTING
#include "startup_diagnostics_test_shims.h"
#else
#include "esp_heap_caps.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "freertos/task.h"
#include "nvs.h"
#endif

extern "C" SemaphoreHandle_t coffee_diagnostic_create(void) {
    return xSemaphoreCreateMutex();
}

extern "C" bool coffee_diagnostic_take(SemaphoreHandle_t mutex) {
    return xSemaphoreTake(mutex, pdMS_TO_TICKS(100)) == pdTRUE;
}

extern "C" void coffee_diagnostic_give(SemaphoreHandle_t mutex) {
    xSemaphoreGive(mutex);
}

extern "C" uint32_t coffee_diagnostic_stack(void) {
    return uxTaskGetStackHighWaterMark(nullptr);
}

extern "C" uint64_t coffee_diagnostic_clock(void) {
    return static_cast<uint64_t>(esp_timer_get_time());
}

extern "C" void coffee_diagnostic_heap(uint32_t *out) {
    const uint32_t internal = MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT;
    out[0] = heap_caps_get_free_size(internal);
    out[1] = heap_caps_get_minimum_free_size(internal);
    out[2] = heap_caps_get_largest_free_block(internal);
    out[3] = heap_caps_get_free_size(MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
}

extern "C" esp_err_t coffee_diagnostic_open(const char *name, nvs_handle_t *handle) {
    return nvs_open(name, NVS_READWRITE, handle);
}

extern "C" bool coffee_diagnostic_missing(esp_err_t code) {
    return code == ESP_ERR_NVS_NOT_FOUND;
}
