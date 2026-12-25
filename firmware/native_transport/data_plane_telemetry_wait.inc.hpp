extern "C" bool coffee_telemetry_receive(void *item, uint32_t wait_ms) {
    auto queue = __atomic_load_n(&s_telemetry_queue, __ATOMIC_ACQUIRE);
    TickType_t wait = pdMS_TO_TICKS(wait_ms);
    if (wait_ms && !wait) wait = 1;
    return queue && xQueueReceive(queue, item, wait) == pdTRUE;
}

extern "C" void coffee_telemetry_signal() {
    xSemaphoreGive(s_telemetry_startup);
}
