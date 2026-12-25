// The reservation pins the queue through the synchronous send.
uint64_t coffee_uart_command_io(uint8_t op, coffee_uart_transfer_t *item, void **handle) {
    switch (op) {
    case COFFEE_ISSUE_CLOCK:
        return (uint64_t)esp_timer_get_time();
#if !defined(ESP_PLATFORM) && !defined(COFFEE_SHOT_REPLAY)
    case COFFEE_ISSUE_NOTIFY:
        coffee_data_plane_pump_strength_startup_notify();
        return 1;
#endif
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
