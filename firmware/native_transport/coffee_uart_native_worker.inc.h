int coffee_uart_write_chunk(unsigned port, const uint8_t *bytes, uint32_t length) {
    return uart_tx_chars((uart_port_t)port, (const char *)bytes, length);
}

int coffee_uart_read_chunk(unsigned port, uint8_t *bytes, uint32_t capacity) {
    return uart_read_bytes((uart_port_t)port, bytes, capacity, 0);
}

uint64_t coffee_uart_worker_time(void) {
    return (uint64_t)esp_timer_get_time();
}

uint32_t coffee_uart_worker_free(void) {
    return (uint32_t)uxTaskGetStackHighWaterMark(NULL);
}

void coffee_uart_wait_tick(void) {
    vTaskDelay(1);
}

void coffee_uart_lock_state(bool enter) {
    if (enter) state_lock();
    else state_unlock();
}

void *coffee_uart_select(void *set, uint32_t wait_ms) {
    return xQueueSelectFromSet((QueueSetHandle_t)set, pdMS_TO_TICKS(wait_ms));
}

bool coffee_uart_receive_command(void *queue, coffee_uart_transfer_t *transfer) {
    return xQueueReceive((QueueHandle_t)queue, transfer, 0) == pdTRUE;
}

// Translate the IDF event into the portable UART driver vocabulary.
uint8_t coffee_uart_receive_event(void *queue, uint8_t *fault) {
    uart_event_t event;
    if (xQueueReceive((QueueHandle_t)queue, &event, 0) != pdTRUE)
        return COFFEE_WORKER_IO_BAD_MEMBER;
    switch (event.type) {
    case UART_DATA: return COFFEE_WORKER_IO_DATA;
    case UART_FRAME_ERR: *fault = COFFEE_UART_HEALTH_FRAME; break;
    case UART_PARITY_ERR: *fault = COFFEE_UART_HEALTH_PARITY; break;
    case UART_FIFO_OVF:
    case UART_BUFFER_FULL: *fault = COFFEE_UART_HEALTH_OVERRUN; break;
    default: return COFFEE_WORKER_IO_OTHER;
    }
    return COFFEE_WORKER_IO_RX_ERROR;
}
