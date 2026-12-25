// The supervisor owns the task lifetime. The RTOS keeps each task parked
// on its start semaphore between sessions. No other task uses its handle.
#ifdef ESP_PLATFORM
__attribute__((noinline, noclone))
#endif
bool idf_create_worker(unsigned direction) {
    TaskHandle_t task = NULL;
    BaseType_t result = xTaskCreatePinnedToCoreWithCaps(
        coffee_uart_worker_task, "coffee_uart", COFFEE_WORKER_STACK_BYTES,
        (void *)(uintptr_t)direction, ESP_TASKD_EVENT_PRIO,
        &task, tskNO_AFFINITY, MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
    return result == pdPASS;
}

void *coffee_uart_binary(void) { return xSemaphoreCreateBinary(); }

void coffee_uart_drop_binary(void *gate) {
    vSemaphoreDelete((SemaphoreHandle_t)gate);
}

bool coffee_uart_give(void *gate) {
    return xSemaphoreGive((SemaphoreHandle_t)gate) == pdTRUE;
}

bool coffee_uart_take(void *gate, uint32_t ms) {
    return xSemaphoreTake((SemaphoreHandle_t)gate,
        ms == UINT32_MAX ? portMAX_DELAY : pdMS_TO_TICKS(ms)) == pdTRUE;
}
