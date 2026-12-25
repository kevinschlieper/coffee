void *coffee_scale_buffer(bool callback) {
    size_t size = callback ? COFFEE_BLE_CALLBACK_QUEUE_DEPTH * sizeof(callback_event_t)
                           : COFFEE_BLE_REQUEST_QUEUE_DEPTH * sizeof(owner_request_t);
    return heap_caps_aligned_alloc(portBYTE_ALIGNMENT, size, MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
}

void coffee_scale_free_buffer(void *storage) {
    heap_caps_free(storage);
}

void *coffee_scale_create_queue(bool callback, void *storage) {
    StaticQueue_t *control = callback ? &callback_queue_control : &request_queue_control;
    memset(control, 0, sizeof(*control));
    return xQueueCreateStatic(callback ? COFFEE_BLE_CALLBACK_QUEUE_DEPTH : COFFEE_BLE_REQUEST_QUEUE_DEPTH,
        callback ? sizeof(callback_event_t) : sizeof(owner_request_t), storage, control);
}

void coffee_scale_delete_queue(bool callback, void *queue) {
    vQueueDelete(queue);
    StaticQueue_t *control = callback ? &callback_queue_control : &request_queue_control;
    memset(control, 0, sizeof(*control));
}

void coffee_scale_bind_queues(void *events, void *requests) {
    callback_queue = events;
    request_queue = requests;
}
