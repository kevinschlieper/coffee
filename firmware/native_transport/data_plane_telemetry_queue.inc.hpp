// Queue slots have no C representation. FreeRTOS copies the complete
// Rust message synchronously and never retains the producer's address.
extern "C" int32_t coffee_telemetry_offer(const void *item, uint32_t *depth) {
    auto queue = __atomic_load_n(&s_telemetry_queue, __ATOMIC_ACQUIRE);
    if (!queue) return -1;
    if (xQueueSend(queue, item, 0) != pdTRUE) return 0;
    if (depth) *depth = uxQueueMessagesWaiting(queue);
    return 1;
}

extern "C" int32_t coffee_telemetry_depth() {
    auto queue = __atomic_load_n(&s_telemetry_queue, __ATOMIC_ACQUIRE);
    return queue ? static_cast<int32_t>(uxQueueMessagesWaiting(queue)) : -1;
}
