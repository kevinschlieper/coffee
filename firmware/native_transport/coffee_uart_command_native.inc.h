// Synchronous primitive operations. SNAPSHOT returns a queue handle and
// leaves the UART state lock held for the Rust ledger reservation.
uint64_t coffee_uart_command_io(uint8_t op, coffee_uart_transfer_t *item, void **handle) {
    switch (op) {
    case COFFEE_ISSUE_RUNNING:
        return generated_command_running();
    case COFFEE_ISSUE_CLOCK:
        return (uint64_t)esp_timer_get_time();
    case COFFEE_ISSUE_BORROW:
        if (!coffee_uart.control_lock ||
            xSemaphoreTake(coffee_uart.control_lock, portMAX_DELAY) != pdTRUE)
            return 0;
        return 1;
    case COFFEE_ISSUE_RELEASE:
        xSemaphoreGive(coffee_uart.control_lock);
        return 1;
#if !defined(ESP_PLATFORM) && !defined(COFFEE_SHOT_REPLAY)
    case COFFEE_ISSUE_NOTIFY:
        coffee_data_plane_pump_strength_startup_notify();
        return 1;
#endif
    case COFFEE_ISSUE_SNAPSHOT: {
        const unsigned port = item->direction;
        state_lock();
        *handle = coffee_uart.command_queues[port];
        return (*handle ? COFFEE_ISSUE_QUEUE : 0) |
            (coffee_uart.worker_queue_sets[port] ? COFFEE_ISSUE_MEMBER : 0) |
            coffee_uart_admission_locked(port, &item->run_generation);
    }
    case COFFEE_ISSUE_LOCK:
        state_lock();
        return 1;
    case COFFEE_ISSUE_UNLOCK:
        state_unlock();
        return 1;
    case COFFEE_ISSUE_SEND:
        return xQueueSend((QueueHandle_t)*handle, item, 0) == pdTRUE;
    default:
        return 0;
    }
}
