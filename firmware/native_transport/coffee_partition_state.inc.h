// Map one IDF observation for the main image and pending-image watchdog.
// Rust decides whether a particular operation requires a tracked image.
#pragma once
static inline uint8_t coffee_partition_state(const esp_partition_t *running) {
    if (!running) return 0;
    esp_ota_img_states_t state = ESP_OTA_IMG_UNDEFINED;
    const int32_t result = esp_ota_get_state_partition(running, &state);
    if (result == ESP_ERR_NOT_FOUND) return 4;
    if (result != ESP_OK) return 0;
    if (state == ESP_OTA_IMG_VALID) return 1;
    return state == ESP_OTA_IMG_PENDING_VERIFY ? 2 : 3;
}
