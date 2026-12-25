// Keep the detached telemetry publication separate from admission.
__attribute__((noinline))
void publish_shot_live_status(TelemetryState *state) {
    if (state == nullptr) return;
    auto &shot_live = state->live;
    coffee_shot_stop_scale_sample_t scale_sample = {};
    coffee_shot_backlog_t backlog = {};
    coffee_cycle_live(&state->cycle, &state->shot_recorder, &shot_live, &scale_sample, &backlog);

    const uint64_t captured_us = now_us();
    const bool machine_stop_observed =
        telemetry_machine_stop_observed(state, &shot_live);
    auto &pressure = state->flow_pressure_candidate;
    coffee_drive_telemetry_t pump = {};
    const uint64_t scale_publication_us =
        scale_sample.valid ? now_us() : 0U;

    portENTER_CRITICAL(&s_lock);
    coffee_pressure_read_locked(&pressure);
    coffee_drive_project_locked(&state->cycle, &shot_live, &state->brew_input,
                                captured_us, &pump);
    portEXIT_CRITICAL(&s_lock);

    coffee_pressure_status_refresh(&pressure, captured_us);
    coffee_cycle_progress(&state->shot_recorder, &pump, &shot_live);

    auto &prepared = state->stop;
    const auto &observed = state->cycle->run;
    const bool prepared_ok = coffee_observe_prepare(&prepared, &observed,
        &state->brew_input, &shot_live, &pump, &scale_sample);

    portENTER_CRITICAL(&s_lock);
    const bool wake = coffee_commit_live_locked(&state->brew_input, &shot_live,
        captured_us, &pressure, &scale_sample, machine_stop_observed,
        &pump, &backlog, prepared_ok ? &prepared : nullptr, &observed,
        scale_publication_us);
    portEXIT_CRITICAL(&s_lock);
    if (wake) coffee_data_plane_control_owner_wake();

    coffee_cycle_timer(&state->bookoo_timer_phase, &state->cycle,
                       &shot_live, &pump, captured_us);
}
