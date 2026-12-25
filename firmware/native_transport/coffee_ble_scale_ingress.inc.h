bool coffee_scale_send_request_locked(void *queue, const coffee_radio_request_t *item) {
    return xQueueSend(queue, item, 0) == pdTRUE;
}

bool coffee_scale_send_callback(void *queue, const coffee_radio_link_t *event) {
    return xQueueSend(queue, event, 0) == pdTRUE;
}

bool coffee_scale_take_request(void *queue, bool peek, coffee_radio_request_t *out) {
    return (peek ? xQueuePeek(queue, out, 0) : xQueueReceive(queue, out, 0)) == pdTRUE;
}

bool coffee_scale_take_callback(void *queue, coffee_radio_link_t *out) {
    return xQueueReceive(queue, out, 0) == pdTRUE;
}

int coffee_scale_queue_depth(void *queue) {
    return (int)uxQueueMessagesWaiting(queue);
}
