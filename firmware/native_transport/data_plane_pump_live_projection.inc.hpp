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
    auto run = s_brew_observations.drive_run_locked();
    run.observing = state->cycle->run.run_active;
    run.observed_generation = state->cycle->run.run_generation;
    run.observed_epoch = state->cycle->run.lifecycle_epoch;
    run.native_timer = state->cycle->native_shot_timer_owned;
    run.at = captured_us;
    coffee_drive_telemetry(&s_pump, &s_recipes, &shot_live, &state->brew_input, &run, &pump);
    portEXIT_CRITICAL(&s_lock);

    coffee_pressure_status_refresh(&pressure, captured_us);
    coffee_cycle_progress(&state->shot_recorder, &pump, &shot_live);

    auto &prepared = state->stop;
    const auto &observed = state->cycle->run;
    const bool prepared_ok = coffee_observe_prepare(&prepared, &observed,
        &state->brew_input, &shot_live, &pump, &scale_sample);

    portENTER_CRITICAL(&s_lock);
    BrewObservationPublicationChanges changes =
        s_brew_observations.publish_live_state_locked(s_status,
            state->brew_input,
            shot_live, captured_us, pressure, scale_sample,
            machine_stop_observed, pump.stop, pump.complete);
    s_status.scale_pending_capacity = COFFEE_SHOT_PENDING_SCALE_EVENTS;
    s_status.scale_pending_depth = backlog.scale_depth;
    s_status.scale_pending_high_water = backlog.scale_high_water;
    s_status.scale_pending_dropped = backlog.scale_dropped;
    s_status.pressure_pending_capacity = COFFEE_SHOT_PENDING_PRESSURE_EVENTS;
    s_status.pressure_pending_depth = backlog.pressure_depth;
    s_status.pressure_pending_high_water = backlog.pressure_high_water;
    s_status.pressure_pending_dropped = backlog.pressure_dropped;
    if (prepared_ok) {
        s_brew_observations.publish_stop_input_locked(&prepared,
            state->cycle->run.run_generation,
            state->cycle->run.lifecycle_epoch, scale_publication_us, &changes);
    }
    if (state->brew_input.timer_state == COFFEE_MACHINE_TIMER_CLEANING ||
        (!pump.shot_active && shot_live.phase != COFFEE_SHOT_LIVE_MACHINE)) {
        coffee_recipes_update(&s_recipes, COFFEE_BOOK_CLEAR_LIVE);
    }
    portEXIT_CRITICAL(&s_lock);
    if (changes.observation_changed ||
        (changes.scale_changed &&
         (shot_live.phase == COFFEE_SHOT_LIVE_MACHINE ||
          shot_live.phase == COFFEE_SHOT_LIVE_TAIL)))
        coffee_data_plane_control_owner_wake();

    coffee_cycle_timer(&state->bookoo_timer_phase, &state->cycle,
                       &shot_live, &pump, captured_us);
}
