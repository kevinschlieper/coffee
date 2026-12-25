// The Rust reservation pins this queue through the synchronous send.
bool coffee_uart_send_command(void *queue, const coffee_uart_transfer_t *item) {
    return xQueueSend((QueueHandle_t)queue, item, 0) == pdTRUE;
}
