extern "C" bool coffee_failure_volume(uint64_t *total, uint64_t *available) {
    return esp_vfs_fat_info("/sd", total, available) == ESP_OK;
}
