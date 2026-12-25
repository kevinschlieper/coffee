// The Rust mailbox selects the operation and owns startup and unwind.
// The caller owns the handles returned by these synchronous calls.
_Static_assert(COFFEE_BREW_RESULT_OK == 0 && COFFEE_BREW_RESULT_BUSY == 1 &&
               COFFEE_BREW_RESULT_TIMEOUT == 2 && COFFEE_BREW_RESULT_UNAVAILABLE == 3 &&
               COFFEE_BREW_RESULT_FAILED == 4 && COFFEE_BREW_RESULT_INVALID_CONFIG == 5 &&
               sizeof(coffee_brew_command_result_t) == 4,
               "brew command result ABI");

SemaphoreHandle_t coffee_brew_create_mutex(void) {
    return xSemaphoreCreateMutex();
}
void coffee_brew_delete_mutex(SemaphoreHandle_t mutex) {
    vSemaphoreDelete(mutex);
}
TaskHandle_t coffee_brew_spawn(void *events) {
    TaskHandle_t task = NULL;
    if (xTaskCreatePinnedToCore(coffee_brew_task, "coffee_brew",
            BREW_TASK_STACK_BYTES, events, ESP_TASKD_EVENT_PRIO - 1, &task,
            tskNO_AFFINITY) != pdPASS) return NULL;
    return task;
}
bool coffee_brew_try_lock(SemaphoreHandle_t mutex, uint32_t timeout_ms) {
    return xSemaphoreTake(mutex, pdMS_TO_TICKS(timeout_ms)) == pdTRUE;
}
void coffee_brew_unlock(SemaphoreHandle_t mutex) { xSemaphoreGive(mutex); }
void coffee_brew_pause(void) { vTaskDelay(pdMS_TO_TICKS(1)); }

uint32_t coffee_brew_stack_free(TaskHandle_t task) {
#ifdef COFFEE_BREW_RUNTIME_HOST_TEST
    (void)task;
    return 0;
#else
    return (uint32_t)uxTaskGetStackHighWaterMark(task);
#endif
}
