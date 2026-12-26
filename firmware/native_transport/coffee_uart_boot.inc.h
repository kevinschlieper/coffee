// The Rust cold-boot owner requests permanent resources on mp_task.
void *coffee_uart_core_storage(size_t bytes) {
    return heap_caps_calloc(1, bytes, MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
}

void *coffee_uart_events(void) {
    return xEventGroupCreate();
}

void *coffee_uart_mutex(void) {
    return xSemaphoreCreateMutex();
}

bool coffee_uart_claim(void) {
    return coffee_machine_uart_reserve_native(COFFEE_PORT_MASK);
}

void coffee_uart_release(void) {
    coffee_machine_uart_release_native(COFFEE_PORT_MASK);
}

void *coffee_uart_spawn(void) {
    TaskHandle_t task = NULL;
    const bool created = xTaskCreatePinnedToCoreWithCaps(
        coffee_uart_supervisor_task, "coffee_uart_owner", COFFEE_SUPERVISOR_STACK_BYTES,
        NULL, ESP_TASKD_EVENT_PRIO, &task, tskNO_AFFINITY,
        MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT) == pdPASS;
    return created ? task : NULL;
}
