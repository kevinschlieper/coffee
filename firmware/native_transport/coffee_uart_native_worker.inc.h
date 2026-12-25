int coffee_uart_tx_io(uint8_t operation, uint32_t target, uint32_t ticks,
                      const uint8_t *bytes, uint32_t length) {
    switch (operation) {
    case COFFEE_WORKER_IO_TX_ENTER:
        state_lock(); return 1;
    case COFFEE_WORKER_IO_TX_LEAVE:
        state_unlock(); return 1;
    case COFFEE_WORKER_IO_TX_WRITE:
        return uart_tx_chars((uart_port_t)target, (const char *)bytes, length);
    case COFFEE_WORKER_IO_PAUSE:
        vTaskDelay(1);
        return 1;
    default: return -1;
    }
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

int coffee_uart_frame_io(unsigned direction, uint8_t operation,
                         coffee_uart_access_t *access) {
    (void)direction;
    switch (operation) {
    case COFFEE_WORKER_IO_CLOCK:
        access->time_us = (uint64_t)esp_timer_get_time();
        return 1;
    case COFFEE_WORKER_IO_ENTER:
        state_lock();
        return 1;
    case COFFEE_WORKER_IO_LEAVE:
        state_unlock();
        return 1;
    default:
        return 0;
    }
}

// Worker primitives independent of session queues.
int coffee_uart_worker_io(unsigned direction, uint8_t operation,
                          coffee_uart_transfer_t *transfer) {
    switch (operation) {
    case COFFEE_WORKER_IO_SAMPLE:
        // IDF reports the minimum unused bytes on this task's stack.
        return (int)uxTaskGetStackHighWaterMark(NULL);
    case COFFEE_WORKER_IO_ENTER:
        state_lock();
        return 1;
    case COFFEE_WORKER_IO_LEAVE:
        state_unlock();
        return 1;
    case COFFEE_WORKER_IO_PAUSE:
        vTaskDelay(1);
        return 1;
    case COFFEE_WORKER_IO_READ: {
        const int count = uart_read_bytes((uart_port_t)direction,
            transfer->bytes, sizeof(transfer->bytes), 0);
        if (count > 0) transfer->time_us = (uint64_t)esp_timer_get_time();
        return count;
    }
    default:
        return 0;
    }
}
