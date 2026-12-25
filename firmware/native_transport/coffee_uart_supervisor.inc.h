int coffee_uart_supervisor_io(uint8_t operation, unsigned port,
                               uint32_t timeout_ms) {
    if (port >= COFFEE_TRANSPORT_PORTS) return ESP_ERR_INVALID_ARG;
    switch (operation) {
    case COFFEE_PAIR_RETRY_CLEANUP:
        vTaskDelay(pdMS_TO_TICKS(timeout_ms));
        break;
    case COFFEE_PAIR_WAIT_RETRY:
        (void)ulTaskNotifyTake(pdTRUE, pdMS_TO_TICKS(timeout_ms));
        return 1;
    default:
        return uart_port_io(operation, port, timeout_ms);
    }
    return COFFEE_OK;
}
