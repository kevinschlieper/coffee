// The Rust mailbox selects the operation and owns startup and unwind.
// Only platform handles and synchronous driver calls remain here.
_Static_assert(COFFEE_BREW_RESULT_OK == 0 && COFFEE_BREW_RESULT_BUSY == 1 &&
               COFFEE_BREW_RESULT_TIMEOUT == 2 && COFFEE_BREW_RESULT_UNAVAILABLE == 3 &&
               COFFEE_BREW_RESULT_FAILED == 4 && COFFEE_BREW_RESULT_INVALID_CONFIG == 5 &&
               sizeof(coffee_brew_command_result_t) == 4,
               "brew command result ABI");

bool coffee_brew_create_mutex(void) {
    s_management_mutex = xSemaphoreCreateMutex();
    return s_management_mutex != NULL;
}
void coffee_brew_delete_mutex(void) {
    vSemaphoreDelete(s_management_mutex);
    s_management_mutex = NULL;
}
bool coffee_brew_spawn(void *events) {
    TaskHandle_t task = NULL;
    if (xTaskCreatePinnedToCore(coffee_brew_task, "coffee_brew",
            BREW_TASK_STACK_BYTES, events, ESP_TASKD_EVENT_PRIO - 1, &task,
            tskNO_AFFINITY) != pdPASS) return false;
    __atomic_store_n(&s_task, task, __ATOMIC_RELEASE);
    return true;
}
bool coffee_brew_has_task(void) {
    return __atomic_load_n(&s_task, __ATOMIC_ACQUIRE) != NULL;
}
bool coffee_brew_try_lock(uint32_t timeout_ms) {
    return xSemaphoreTake(s_management_mutex, pdMS_TO_TICKS(timeout_ms)) == pdTRUE;
}
void coffee_brew_unlock(void) { xSemaphoreGive(s_management_mutex); }
void coffee_brew_pause(void) { vTaskDelay(pdMS_TO_TICKS(1)); }

uint32_t coffee_brew_runtime_stack_min_free_bytes(void) {
#ifdef COFFEE_BREW_RUNTIME_HOST_TEST
    return 0;
#else
    TaskHandle_t task = __atomic_load_n(&s_task, __ATOMIC_ACQUIRE);
    return task == NULL ? 0 : (uint32_t)uxTaskGetStackHighWaterMark(task);
#endif
}
