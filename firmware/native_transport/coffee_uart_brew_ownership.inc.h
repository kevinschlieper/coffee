// Platform mutex. Neither acquisition nor release exposes control memory.
bool coffee_signal_take(void) {
    return coffee_uart.control_lock &&
        xSemaphoreTake(coffee_uart.control_lock, portMAX_DELAY) == pdTRUE;
}

void coffee_signal_give(void) {
    xSemaphoreGive(coffee_uart.control_lock);
}
