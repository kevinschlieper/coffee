// Synchronous semaphore operations. The handle never points at the core.
bool coffee_signal_take(void *mutex) {
    return xSemaphoreTake(mutex, portMAX_DELAY) == pdTRUE;
}

void coffee_signal_give(void *mutex) {
    xSemaphoreGive(mutex);
}
