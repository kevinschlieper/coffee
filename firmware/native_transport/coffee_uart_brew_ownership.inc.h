// Platform operations for the Rust signal owner. Publish the detached
// ownership mask while the same mutex still excludes competing updates.
void *coffee_signal_take(void) {
    if (!coffee_uart.control_lock || !coffee_uart.control_core ||
        xSemaphoreTake(coffee_uart.control_lock, portMAX_DELAY) != pdTRUE)
        return NULL;
    return coffee_uart.control_core;
}

void coffee_signal_give(bool publish) {
    if (publish) control_sync_owned_mask_locked();
    xSemaphoreGive(coffee_uart.control_lock);
}
