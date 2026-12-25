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

// False means the queue has not been published. Otherwise return the
// nonblocking send result and the depth observed after a successful copy.
extern "C" bool coffee_capture_send(const coffee_capture_record_t *record,
                                      bool *sent, uint32_t *depth) {
    auto queue = __atomic_load_n(&s_telemetry_queue, __ATOMIC_ACQUIRE);
    if (!queue) return false;
    TelemetryInput input = {};
    input.kind = TELEMETRY_INPUT_CAPTURE;
    input.value.capture = *record;
    *sent = xQueueSend(queue, &input, 0) == pdTRUE;
    if (*sent) *depth = uxQueueMessagesWaiting(queue);
    return true;
}

#include "sensor_ingress.hpp"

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

extern "C" void coffee_data_plane_stop_input_run_begin(
    uint32_t run_generation, uint64_t admission_us,
    uint32_t capture_sequence_cutoff) {
    if (run_generation == 0 || admission_us == 0) return;
    portENTER_CRITICAL(&s_lock);
    coffee_run_begin_locked(run_generation,
        admission_us, capture_sequence_cutoff);
    portEXIT_CRITICAL(&s_lock);
    coffee_data_plane_control_owner_wake();
}

extern "C" void coffee_data_plane_stop_input_run_invalidate(
    uint32_t run_generation) {
    portENTER_CRITICAL(&s_lock);
    const bool changed =
        coffee_run_invalidate_locked(run_generation);
    portEXIT_CRITICAL(&s_lock);
    if (changed) coffee_data_plane_control_owner_wake();
}

extern "C" bool coffee_data_plane_stop_input_snapshot(
    uint32_t run_generation, coffee_stop_input_snapshot_t *snapshot) {
    if (snapshot == nullptr || run_generation == 0) return false;
    portENTER_CRITICAL(&s_lock);
    const bool copied = coffee_stop_copy_locked(
        run_generation, snapshot);
    portEXIT_CRITICAL(&s_lock);
    if (!copied) return false;
    snapshot->read_us = now_us();
    return snapshot->read_us != 0;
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
