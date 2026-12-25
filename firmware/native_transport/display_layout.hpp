#pragma once
// The platform supplies PSRAM and the display mailbox mutex.
extern "C" void *coffee_layout_allocate(size_t size) {
    return heap_caps_calloc(1, size, MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
}

extern "C" bool coffee_layout_lock(SemaphoreHandle_t mutex, bool wait) {
    return xSemaphoreTake(mutex, wait ? portMAX_DELAY : 0) == pdTRUE;
}

extern "C" void coffee_layout_unlock(SemaphoreHandle_t mutex) {
    xSemaphoreGive(mutex);
}
