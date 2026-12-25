extern "C" void coffee_failure_shots(uint32_t *depth, uint32_t *high, uint32_t *dropped) {
    *depth = s_shot_event_queue ? uxQueueMessagesWaiting(s_shot_event_queue) : 0;
    portENTER_CRITICAL(&s_lock);
    *high = s_status.shot_queue_high_water;
    *dropped = s_status.shot_queue_dropped;
    portEXIT_CRITICAL(&s_lock);
}

extern "C" bool coffee_failure_volume(uint64_t *total, uint64_t *available) {
    return esp_vfs_fat_info("/sd", total, available) == ESP_OK;
}
