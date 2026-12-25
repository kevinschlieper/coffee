extern "C" void coffee_data_plane_set_identity(const char *runtime_id,
                                                 const char *profile_revision,
                                                 const char *firmware_revision,
                                                 const char *transport_revision) {
    portENTER_CRITICAL(&s_lock);
    const bool notify_pump_worker = coffee_identity_bind_locked(
        runtime_id,
        profile_revision, firmware_revision, transport_revision);
    portEXIT_CRITICAL(&s_lock);
    if (notify_pump_worker) pump_strength_notify_worker();
}

extern "C" bool coffee_data_plane_snapshot(coffee_machine_snapshot_t *snapshot) {
    if (snapshot == nullptr) return false;
    portENTER_CRITICAL(&s_lock);
    coffee_machine_locked(snapshot);
    coffee_target_read(&snapshot->target_temperature_c, &snapshot->steam_target_temperature_c);
    coffee_rotation_machine_locked(snapshot);
    portEXIT_CRITICAL(&s_lock);
    coffee_machine_refresh(snapshot, now_us());
    return true;
}

extern "C" bool coffee_data_plane_stop_learning_completion(
    uint32_t expected_sequence, coffee_shot_completed_summary_t *summary) {
    if (summary == nullptr || expected_sequence == 0) return false;
    portENTER_CRITICAL(&s_lock);
    const bool current = coffee_completion_locked(expected_sequence, summary);
    portEXIT_CRITICAL(&s_lock);
    return current;
}

extern "C" bool coffee_data_plane_brew_input(coffee_brew_input_t *input) {
    if (input == nullptr) return false;
    portENTER_CRITICAL(&s_lock);
    coffee_signals_locked(input);
    portEXIT_CRITICAL(&s_lock);
    return true;
}
