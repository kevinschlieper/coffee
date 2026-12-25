extern "C" bool coffee_log_send(QueueHandle_t queue, const coffee_log_request_t *request) {
    return xQueueSend(queue, request, 0) == pdTRUE;
}
extern "C" bool coffee_log_receive(QueueHandle_t queue, coffee_log_request_t *request) {
    return xQueueReceive(queue, request, 0) == pdTRUE;
}

extern "C" void *coffee_query_allocate(size_t size, bool external) {
    return heap_caps_calloc(1, size, MALLOC_CAP_8BIT |
        (external ? MALLOC_CAP_SPIRAM : MALLOC_CAP_INTERNAL));
}

extern "C" bool coffee_query_send(ShotRequestQueue queue, const coffee_shot_request_t *request) {
    return xQueueSend(queue, request, 0) == pdTRUE;
}
