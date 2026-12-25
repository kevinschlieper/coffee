extern "C" bool coffee_telemetry_receive(QueueHandle_t queue, void *item, uint32_t wait_ms) {
    TickType_t wait = pdMS_TO_TICKS(wait_ms);
    if (wait_ms && !wait) wait = 1;
    return xQueueReceive(queue, item, wait) == pdTRUE;
}

extern "C" void coffee_telemetry_signal(SemaphoreHandle_t gate) {
    xSemaphoreGive(gate);
}
