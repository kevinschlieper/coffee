// Queue slots have no C representation. FreeRTOS copies the complete
// Rust message synchronously and never retains the producer's address.
extern "C" bool coffee_telemetry_offer(QueueHandle_t queue, const void *item, uint32_t *depth) {
    if (xQueueSend(queue, item, 0) != pdTRUE) return false;
    if (depth) *depth = uxQueueMessagesWaiting(queue);
    return true;
}

extern "C" uint32_t coffee_telemetry_depth(QueueHandle_t queue) {
    return uxQueueMessagesWaiting(queue);
}
