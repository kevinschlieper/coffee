#include "display_layout.hpp"

extern "C" bool coffee_data_plane_display_model(coffee_display_model_t *model) {
    if (model == nullptr) return false;
    portENTER_CRITICAL(&s_lock);
    const bool available = coffee_display_read_locked(model);
    portEXIT_CRITICAL(&s_lock);
    return available;
}

extern "C" void coffee_data_plane_display_context(const coffee_display_frame_t *frame) {
    if (frame == nullptr) return;
    portENTER_CRITICAL(&s_lock);
    coffee_display_context_locked(frame);
    portEXIT_CRITICAL(&s_lock);
}

extern "C" void coffee_data_plane_display_profile(coffee_display_profile_t *profile) {
    portENTER_CRITICAL(&s_lock);
    coffee_panel_profile_locked(profile, now_us());
    portEXIT_CRITICAL(&s_lock);
}

extern "C" void coffee_data_plane_start_error(char *buffer,
                                                size_t capacity) {
    if (buffer == nullptr || capacity == 0) return;
    portENTER_CRITICAL(&s_lock);
    coffee_text_copy(buffer, capacity, s_data_plane_start_error);
    portEXIT_CRITICAL(&s_lock);
}

extern "C" bool coffee_data_plane_display_ui_wake(
    const char *expected_runtime, uint8_t seconds) {
    const uint64_t now = now_us();
    portENTER_CRITICAL(&s_lock);
    const bool accepted = coffee_wake_request_locked(
        expected_runtime, seconds, now, coffee_data_plane_started());
    portEXIT_CRITICAL(&s_lock);
    return accepted;
}

extern "C" bool coffee_data_plane_display_rotation_initialize(
    uint8_t rotation) {
    portENTER_CRITICAL(&s_lock);
    const bool accepted = coffee_rotation_init_locked(rotation, coffee_data_plane_started());
    portEXIT_CRITICAL(&s_lock);
    return accepted;
}
