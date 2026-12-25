// Platform primitives for cold boot. Only mp_task writes these handles
// before the supervisor starts. They survive VM and UART session restarts.
void *coffee_uart_core_storage(size_t bytes) {
    return heap_caps_calloc(1, bytes, MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
}

bool coffee_uart_events(void) {
    if (!coffee_uart.control_events) coffee_uart.control_events = xEventGroupCreate();
    return coffee_uart.control_events != NULL;
}

bool coffee_uart_control_lock(void) {
    if (!coffee_uart.control_lock) coffee_uart.control_lock = xSemaphoreCreateMutex();
    return coffee_uart.control_lock != NULL;
}

bool coffee_uart_tx_lock(unsigned port) {
    if (port >= COFFEE_TRANSPORT_PORTS) return false;
    if (!coffee_uart.tx_locks[port]) coffee_uart.tx_locks[port] = xSemaphoreCreateMutex();
    return coffee_uart.tx_locks[port] != NULL;
}

bool coffee_uart_claim(void) {
    return coffee_machine_uart_reserve_native(COFFEE_PORT_MASK);
}

void coffee_uart_release(void) {
    coffee_machine_uart_release_native(COFFEE_PORT_MASK);
}

bool coffee_uart_spawn(void) {
    const bool created = xTaskCreatePinnedToCoreWithCaps(
        coffee_uart_supervisor_task, "coffee_uart_owner", COFFEE_SUPERVISOR_STACK_BYTES,
        NULL, ESP_TASKD_EVENT_PRIO, &coffee_uart.supervisor, tskNO_AFFINITY,
        MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT) == pdPASS;
    if (!created) coffee_uart.supervisor = NULL;
    return created;
}

// The port calls this only before the VM mounts /flash. Release the
// temporary file buffer before the launch can allocate permanent storage.
void coffee_machine_boot(void) {
    coffee_profile_acquire();
    coffee_uart_boot();
}
