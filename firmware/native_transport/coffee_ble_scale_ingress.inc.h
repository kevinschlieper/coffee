bool coffee_ble_brew_timer_event(const coffee_bookoo_timer_event_t *event) {
    if (event == NULL) return false;
    TaskHandle_t task = NULL;
    bool accepted = false;
    portENTER_CRITICAL(&owner_mux);
    const bool online = initialized && request_queue != NULL &&
        manager_task_handle != NULL && coffee_scale_lifecycle_state_locked() != COFFEE_SCALE_FAILED;
    accepted = coffee_timer_admit(event, online, (uint64_t)esp_timer_get_time(),
        COFFEE_BLE_MTU_SETUP_TIMEOUT_US, ESP_ERR_INVALID_STATE);
    if (accepted) task = manager_task_handle;
    portEXIT_CRITICAL(&owner_mux);
    if (task != NULL) xTaskNotifyGive(task);
    return accepted;
}

bool coffee_scale_send_callback(const coffee_radio_link_t *event) {
    QueueHandle_t queue = callback_queue;
    return queue && xQueueSend(queue, event, 0) == pdTRUE;
}
