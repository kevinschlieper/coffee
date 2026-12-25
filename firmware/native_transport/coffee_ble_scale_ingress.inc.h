bool coffee_ble_brew_timer_event(const coffee_bookoo_timer_event_t *event) {
    return coffee_scale_timer_event(event, COFFEE_BLE_MTU_SETUP_TIMEOUT_US, ESP_ERR_INVALID_STATE);
}

bool coffee_scale_request_queue_ready(void) {
    return request_queue != NULL;
}

bool coffee_scale_manager_ready(void) {
    return manager_task_handle != NULL;
}

bool coffee_scale_send_request_locked(const coffee_radio_request_t *item) {
    return request_queue && xQueueSend(request_queue, item, 0) == pdTRUE;
}

bool coffee_scale_send_callback(const coffee_radio_link_t *event) {
    QueueHandle_t queue = callback_queue;
    return queue && xQueueSend(queue, event, 0) == pdTRUE;
}
