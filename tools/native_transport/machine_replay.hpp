#pragma once
// The booted machine runs on the simulated board, without MicroPython.
// Observe the live owners through the same snapshot and job interfaces
// as a workspace. Fault cases run in a different process.
extern "C" void replay_retry_pair(void);
extern "C" void replay_supervisor_end(void);
extern "C" void replay_client_begin(void);
extern "C" int replay_client_handoff(void);
static bool observe_detach;
extern "C" void replay_between_clients() {
    coffee_stop_input_snapshot_t old = {};
    assert(!coffee_uart_copy_current_stop_input(&old));
    if (observe_detach) {
        drain_telemetry();
        telemetry_turn();
        assert(storage_status().shot_live.phase == COFFEE_SHOT_LIVE_MACHINE);
        assert(!coffee_uart_copy_current_stop_input(&old));
    }
}

#include "panel_replay.hpp"
// Give the recorder an actual stable baseline, a 36 g pour and
// fresh notifications throughout the two-second settling window.
static uint64_t next_sample = 950000;
static uint32_t radio_sequence;
static void advance_radio(uint64_t until) {
    assert(g_now_us <= until);
    while (next_sample <= until) {
        assert(next_sample >= g_now_us);
        g_now_us = next_sample;
        next_sample += 125000; // 8 Hz provides five readings in the baseline window.
        // The scale returns to zero after the automatic tare. The first
        // drops arrive two seconds into the shot, then 4.5 g per second.
        const uint16_t weight = g_now_us < 4000000 ? 0 :
            g_now_us >= 12000000 ? 3600 : (g_now_us - 4000000) * 450 / 1000000;
        replay_scale_sample(weight, ++radio_sequence);
        drain_telemetry();
    }
    g_now_us = until;
}

#include "pump_replay.hpp"

static void run_sd_task() {
    coffee_storage_task(nullptr);
    assert(!coffee_test_storage_pending());
    coffee_shot_store_close(&storage.db);
}

static coffee_shot_recipe_t replay_recipe() {
    coffee_shot_recipe_t recipe = {};
    assert(coffee_data_plane_selected_recipe(&recipe));
    return recipe;
}

static bool replay_machine_shot(const char *dir) {
    machine_storage = true;
    auto &queue = startup_events;
    g_now_us = 500000;
    replay_client_begin();
    drain_telemetry();
    assert(coffee_data_plane_started() && coffee_test_bound_events() == &queue);
    assert(launches == 3);
    const auto initial_status = storage_status();
    panel_replay::start();
    assert(initial_status.touch_input_available);
    assert(initial_status.storage_errors == 2 &&
           strstr(initial_status.storage_error, "allocation failed at storage task"));
    const auto boot = replay_snapshot();
    assert(isnan(boot.temperature_c) && isnan(boot.sensor_temperature_c));
    assert(boot.sample_age_ms == UINT32_MAX && boot.steam_mode_known &&
           !boot.steam_mode && boot.steam_mode_source == COFFEE_STEAM_MODE_SOURCE_ASSUMED_BREW);
    assert(boot.effective_target_temperature_c == 96.0f &&
           boot.display_offset_c == 10.0f);
    assert(initial_status.shot_queue_capacity == queue.capacity);
    const auto initial = replay_recipe();
    const auto pump = replay_pump();
    assert(initial.is_unspecified && !strcmp(initial.id, "unspecified") &&
           !strcmp(pump.selected_recipe_id, initial.id) &&
           pump.selected_recipe_revision == initial.revision &&
           pump.selected_percent == COFFEE_PUMP_STRENGTH_DEFAULT_PERCENT);
    assert(mkdir(dir, 0700) == 0);
    const auto database_path = std::string(dir) + "/shot.db";
    const auto path = database_path.c_str();
    kShotDataDirectory = dir;
    kShotDatabasePath = path;
    resource_test::root = dir;
    replay_start(&sd_task, run_sd_task, SD_TURN);
    assert(mount_attempts == 1 && storage_status().shot_store_state == 1);

    // Every request goes through the queue installed at boot. The client
    // sees only the detached result, never the task's SQLite or JSON slots.
    static char output[COFFEE_SHOT_JOB_RESULT_MAX + 1];
    coffee_shot_request_t request = {};
    auto submit = [&](uint8_t kind) {
        request.kind = kind;
        s_query_ui_observed_job_id = coffee_data_plane_shot_submit(&request);
        assert(s_query_ui_observed_job_id != 0 && request.job_id == s_query_ui_observed_job_id);
        assert(job_status(request.job_id).state == 1);
        s_query_ui_observed_state = 0;
    };
    auto collect = [&](const char *expected) {
        for (unsigned i = 0; i < 32 && job_status(request.job_id).state == 1; ++i)
            replay_step(&sd_task, SD_TURN);
        const auto slot = job_status(request.job_id);
        assert(s_query_ui_observed_state == slot.state);
        if (!expected) {
            assert(slot.state == 3 && slot.length == 0 && slot.error[0]);
            return;
        }
        assert(slot.state == 2 && slot.length && slot.length < sizeof(output));
        for (uint32_t offset = 0; offset < slot.length;) {
            uint8_t bytes[1024];
            uint16_t length, total;
            assert(coffee_data_plane_job_payload(request.job_id, offset, bytes,
                                                 sizeof(bytes), &length, &total));
            assert(total == slot.length && length && offset + length <= total);
            memcpy(output + offset, bytes, length);
            offset += length;
        }
        output[slot.length] = 0;
        assert(strlen(output) == slot.length && strstr(output, expected));
        if (slot.length <= sizeof(slot.bytes))
            assert(!memcmp(slot.bytes, output, slot.length));
    };
    auto issue = [&](uint8_t kind, const char *expected) {
        submit(kind);
        collect(expected);
    };
    auto &edit = request.recipe;
    strcpy(edit.id, "espresso");
    strcpy(edit.name, "Espresso");
    strcpy(edit.coffee_kind, "espresso");
    strcpy(edit.coffee_beans, "House");
    edit.coffee_weight_g = 18;
    edit.grind_number = 9;
    edit.grind_letter = 'E';
    edit.pump_strength_percent = 75;
    edit.target_output_g = 40;
    edit.target_time_s = 30;
    issue(COFFEE_SHOT_REQUEST_RECIPE_CREATE, "\"revision\":1");
    strcpy(request.id, edit.id);
    request.revision = 1;
    issue(COFFEE_SHOT_REQUEST_RECIPE_SELECT, "\"pump_strength_percent\":75");
    assert(replay_recipe().revision == 1);
    const uint8_t peer[6] = {1,2,3,4,5,6};
    replay_scale_connect(peer, observe_detach);
    drain_telemetry();
    auto flush = [&]() {
        while (queue.count) {
            const auto prior = queue.count;
            replay_step(&sd_task, SD_TURN);
            assert(queue.count < prior);
        }
    };
    auto approach = [&](uint64_t at) {
        // Drain storage independently of the 1 Hz machine traffic, leaving
        // room for the four tare events in addition to the 8 Hz samples.
        advance_radio(at - 500000);
        flush();
        advance_radio(at);
    };
    int32_t history_error;
    assert(coffee_history_set(true, &history_error) && !history_error);
    advance_radio(1000000);
    assert(parse_gicar_cycle_at(nullptr, false, 1000000));
    replay_step(&sd_task, SD_TURN);
    advance_radio(2000000);
    assert(parse_gicar_cycle_at(nullptr, true, 2000000));
    assert(queue.count && queue.events[0].type == COFFEE_SHOT_EVENT_START);
    char id[COFFEE_SHOT_ID_BYTES] = {};
    strcpy(id, queue.events[0].start.id);
    const auto running = replay_pump();
    assert(running.shot_active && !strcmp(running.shot_id, id));
    assert(queue.events[0].start.recipe_revision == 1);
    bool pump_recorded = false;
    for (uint64_t at = 3000000; at <= 6000000; at += 1000000) {
        approach(at);
        assert(parse_gicar_cycle_at(nullptr, false, at));
        const int pump = pump_sample_percent(queue, id, 0);
        if (pump != -2) {
            assert(!pump_recorded && pump == 75);
            pump_recorded = true;
        }
        flush();
    }
    assert(pump_recorded);
    edit.expected_revision = 1;
    edit.pump_strength_percent = 65;
    issue(COFFEE_SHOT_REQUEST_RECIPE_REVISE, "\"revision\":2");
    strcpy(request.id, edit.id);
    request.revision = 2;
    issue(COFFEE_SHOT_REQUEST_RECIPE_SELECT, "\"pump_strength_percent\":65");
    assert(storage_status().shot_live.recipe_revision == 1 && replay_recipe().revision == 2);
    panel_replay::rotate_during_shot(edit.id);
    // The workspace confirms health while its shot is still live.
    // Subsequent reattachment and storage errors cannot reopen this boot.
    coffee_data_plane_startup_confirmed();
    const auto confirmed_at = boot_nvs::writes.size();
    const auto acknowledged = replay_delayed_ack(id);

    // A client cursor is independent of the recorder and the brew owner.
    // Reattachment must preserve the frame history and its sequence.
    coffee_machine_event_batch_t before = {};
    assert(coffee_data_plane_machine_events(0, 16, &before) && before.count == 6 &&
           !before.lost && before.newest_sequence == 6);
    const auto &pressed = before.records[1];
    assert(pressed.direction == COFFEE_DIR_GICAR_TO_LCC && pressed.length == 18 &&
           pressed.rx_us == 2000000 && pressed.frame_ready_us == 2000000 &&
           pressed.original[1] == 8 && !memcmp(pressed.original, pressed.output, 18));
    // Revoke and replace the client between the second and third bytes.
    // The control core checks that the original frame emerges unmodified.
    assert(coffee_identity_matches_locked("a"));
    assert(coffee_data_plane_display_ui_wake("a", 30));
    coffee_stop_input_snapshot_t prior = {}, renewed = {};
    assert(coffee_uart_copy_current_stop_input(&prior));
    assert(replay_client_handoff() == 0);
    assert(!coffee_uart_copy_current_stop_input(&renewed));
    assert(launches == 3);
    uint64_t deadline;
    assert(coffee_identity_matches_locked("b") && !coffee_wake_take_locked(&deadline));
    panel_replay::after_attach();
    flush();
    const auto revoked = replay_pump();
    const auto live = storage_status().shot_live;
    assert(!revoked.active_override && !revoked.shot_active &&
           live.phase == COFFEE_SHOT_LIVE_MACHINE && live.recipe_revision == 1);
    for (uint64_t at = 7000000; at < 12000000; at += 1000000) {
        approach(at);
        assert(parse_gicar_cycle_at(nullptr, false, at));
        const auto active = storage_status().shot_live;
        assert(active.phase == COFFEE_SHOT_LIVE_MACHINE && !strcmp(active.shot_id, id) &&
               replay_snapshot().timer_state == COFFEE_MACHINE_TIMER_SHOT);
        flush();
    }
    assert(coffee_uart_copy_current_stop_input(&renewed) && renewed.ready &&
           renewed.run_generation == prior.run_generation &&
           renewed.lifecycle_epoch != prior.lifecycle_epoch &&
           renewed.brew_input.gicar_known && renewed.brew_input.lcc_known);
    coffee_machine_event_batch_t after = {};
    assert(coffee_data_plane_machine_events(before.newest_sequence, 16, &after) &&
           after.count == 6 && !after.lost && after.records[0].sequence == 7 &&
           after.records[0].direction == COFFEE_DIR_LCC_TO_GICAR &&
           after.records[0].length == 5 && !memcmp(after.records[0].original, after.records[0].output,5) &&
           after.records[1].rx_us == 7000000 && after.newest_sequence == 12);
    approach(12000000);
    assert(parse_gicar_cycle_at(nullptr, true, 12000000));
    flush();
    assert(storage_status().shot_live.phase == COFFEE_SHOT_LIVE_TAIL);
    while (g_now_us < 15000000 && storage_status().shot_live.phase == COFFEE_SHOT_LIVE_TAIL) {
        advance_radio(next_sample);
        flush();
    }
    const auto final = storage_status().shot_live;
    assert(final.phase == COFFEE_SHOT_LIVE_IDLE && final.completed.has_final_yield &&
           final.completed.final_yield_cg == 3600 && final.completed.recipe_revision == 1 &&
           final.completed.scale_tail_reason == COFFEE_SHOT_SCALE_TAIL_STABLE);
    replay_host_failure(observe_detach);
    drain_telemetry();
    panel_replay::finish();
    strcpy(request.id, id);
    issue(COFFEE_SHOT_REQUEST_SHOT_DETAIL, "\"recipe_revision\":1");
    request.limit = 4;
    request.recording_columns = 1;
    issue(COFFEE_SHOT_REQUEST_RECORDING_SAMPLES, "\"items\":[");
    request.recording_columns = 2;
    issue(COFFEE_SHOT_REQUEST_RECORDING_SAMPLES, "\"items\":[");
    issue(COFFEE_SHOT_REQUEST_RECORDING_PRESSURE_EVENTS, "\"items\":[");
    issue(COFFEE_SHOT_REQUEST_RECORDING_SCALE_EVENTS, "\"items\":[");
    request.recording_columns = 0;
    issue(COFFEE_SHOT_REQUEST_SHOT_PAGE, "\"total_count\":");
    issue(COFFEE_SHOT_REQUEST_SHOT_SAMPLES, "\"items\":[");
    issue(COFFEE_SHOT_REQUEST_SHOT_SCALE_EVENTS, "\"items\":[");
    issue(COFFEE_SHOT_REQUEST_SHOT_PRESSURE_EVENTS, "\"items\":[");
    issue(COFFEE_SHOT_REQUEST_FLOW_DEBUG_PAGE, "\"records\":[");
    issue(COFFEE_SHOT_REQUEST_REVIEW_GET, "\"revision\":0");
    request.review = {};
    strcpy(request.review.notes, "balanced");
    issue(COFFEE_SHOT_REQUEST_REVIEW_SAVE, "\"notes\":\"balanced\"");
    issue(COFFEE_SHOT_REQUEST_REVIEW_SAVE, nullptr); // stale revision
    assert(storage_status().shot_store_state == 1);
    request.stop_learning = {};
    strcpy(request.stop_learning.shot_id, id);
    strcpy(request.stop_learning.profile_key, "espresso");
    request.stop_learning.target_cg = 4000;
    request.stop_learning.final_yield_cg = 4100;
    coffee_stop_learning_runtime_status_t correction = {};
    issue(COFFEE_SHOT_REQUEST_STOP_LEARNING_UPDATE, "\"correction_cg\":25");
    assert(coffee_data_plane_stop_learning_status(&correction) &&
           !correction.pending && correction.loaded && correction.correction_cg == 25);
    issue(COFFEE_SHOT_REQUEST_STOP_LEARNING_RESET, "\"state\":\"reset\"");
    assert(coffee_data_plane_stop_learning_status(&correction) &&
           !correction.pending && correction.loaded && !correction.correction_cg);
    request.payload = {};
    coffee_temperature_learning_runtime_status_t thermal = {};
    issue(COFFEE_SHOT_REQUEST_TEMPERATURE_LEARNING_RESET, "\"state\":\"reset\"");
    assert(read_thermal(&thermal) &&
           !thermal.reset_pending && !thermal.pending && thermal.loaded && !thermal.error[0]);
    request.id[0] = 0;
    request.payload.statistics_page = {};
    request.payload.statistics_page.to_utc_us = INT64_MAX;
    issue(COFFEE_SHOT_REQUEST_SHOT_STATISTICS_PAGE, "\"snapshot_rowid\":");

    // A failed subsequent transaction must preserve both the completed
    // shot and the previously selected revision across a real reopen.
    edit.expected_revision = 2;
    edit.pump_strength_percent = 77;
    coffee_sqlite_vfs_fail_next(COFFEE_SQLITE_VFS_FAIL_SYNC);
    issue(COFFEE_SHOT_REQUEST_RECIPE_REVISE, nullptr);
    const auto sync_failures = coffee_sqlite_vfs_test_failures_consumed();
    assert(sync_failures == 1);
    assert(storage_status().shot_store_state == 2 && storage_status().shot_store_error[0]);
    submit(COFFEE_SHOT_REQUEST_TEMPERATURE_LEARNING_RESET);
    g_now_us += 4999999;
    replay_step(&sd_task, SD_TURN);
    assert(storage_status().shot_store_state == 2 && job_status(request.job_id).state == 1);
    ++g_now_us;
    replay_step(&sd_task, SD_TURN);
    assert(storage_status().shot_store_state == 1);
    collect("revision");
    assert(read_thermal(&thermal) && thermal.loaded && !thermal.reset_pending && !thermal.error[0]);
    const auto restored = replay_recipe();
    assert(restored.revision == 2 && restored.pump_strength_percent == 65);
    strcpy(request.id, id);
    issue(COFFEE_SHOT_REQUEST_SHOT_DETAIL, "\"recipe_revision\":1");
    assert(strstr(output, "\"final_yield_cg\":3600"));
    // The queued profile is a separate allocation. Check the source
    // document survives a multi-chunk round trip and the response NUL.
    static char source[9000];
    memset(source, ' ', sizeof(source));
    source[0] = '{';
    source[sizeof(source)-1] = '}';
    edit.expected_revision = 0;
    strcpy(edit.id, "draft");
    auto submit_profile = [&](uint32_t kind, const void *program, size_t size,
                              const char *text, size_t length) {
        assert(coffee_recipe_profile_submit(&edit, kind, program, size, text, length,
                                             &request.job_id) == COFFEE_PROFILE_QUEUED);
        assert(request.job_id && job_status(request.job_id).state == 1);
        s_query_ui_observed_job_id = request.job_id;
        s_query_ui_observed_state = 0;
    };
    char document[sizeof(source)];
    memcpy(document, source, sizeof(source));
    submit_profile(COFFEE_RECIPE_DRAFT, nullptr, 0, document, sizeof(document));
    memset(document, '!', sizeof(document)); // The VM is free to reuse its buffer now.
    collect("\"profile_kind\":\"draft\"");
    strcpy(request.id, "draft");
    request.revision = 1;
    issue(COFFEE_SHOT_REQUEST_RECIPE_DETAIL, "\"profile\":{");
    const char *profile = strstr(output, "\"profile\":") + strlen("\"profile\":");
    assert(!memcmp(profile, source, sizeof(source)) && !strcmp(profile + sizeof(source), "}"));
    issue(COFFEE_SHOT_REQUEST_RECIPE_SELECT, nullptr);
    assert(replay_recipe().revision == 2);
    issue(COFFEE_SHOT_REQUEST_RECIPE_ARCHIVE, "\"archived\":true");
    // Import both a ramp and a hold through the same job queue as
    // profile_save. The stored percentage follows the opening command.
    strcpy(edit.id, "drive");
    for (unsigned revision = 0; revision < 2; ++revision) {
        coffee_profile_program_t program = {};
        program.version = COFFEE_RECIPE_PROFILE_VERSION;
        program.stage_count = 1;
        auto &opening = program.stages[0];
        opening.pump = COFFEE_PROFILE_PUMP_DRIVE;
        opening.start = 47.5f;
        opening.end = 83.5f;
        opening.curve = revision ? COFFEE_PROFILE_CURVE_HOLD : COFFEE_PROFILE_CURVE_LINEAR;
        opening.axis = COFFEE_PROFILE_STAGE_TIME;
        opening.span = 3;
        edit.expected_revision = revision;
        edit.pump_strength_percent = 0;
        alignas(coffee_profile_program_t) uint8_t bytes[sizeof(program) + 1];
        memcpy(bytes + 1, &program, sizeof(program));
        submit_profile(COFFEE_RECIPE_STAGES, bytes + 1, sizeof(program), "{}", 2);
        memset(bytes, 0, sizeof(bytes));
        collect(revision ? "\"pump_strength_percent\":83" : "\"pump_strength_percent\":47");
    }
    assert(!sd_pending && !queue.count && !storage_status().shot_queue_dropped);
    replay_stop(&sd_task);
    const auto records = storage_status();
    assert(records.active_path[0] && !records.storage_queue_depth);
    const auto log = resource_test::read(resource_test::root + "/" + records.active_path);
    // The idle record was written while client a was active. Records
    // written after replacement carry b, while the shot keeps a.
    const auto first = log.find("\"runtime_id\":\"a\"");
    const auto second = log.find("\"runtime_id\":\"b\"");
    assert(second != std::string::npos && first < second);
    assert(log.find("\"profile_revision\":\"" PROFILE_REVISION "\"", second) != std::string::npos);

    // Reopen on this thread. SQLite connections belong to their task
    // even after the last scheduled turn.
    auto &db = storage.db;
    assert(coffee_shot_store_open(&db, path) == SQLITE_OK);
    coffee_shot_record_t shot = {};
    assert(coffee_shot_store_shot_detail(&db, id, &shot) == SQLITE_OK);
    assert(shot.status == COFFEE_SHOT_COMPLETE && shot.has_end &&
           shot.start_monotonic_us == 2000100 && shot.end_monotonic_us == 12000100);
    assert(shot.has_scale_tail_reason && shot.scale_tail_reason == COFFEE_SHOT_SCALE_TAIL_STABLE);
    assert(!storage_status().shot_queue_dropped);
    assert(shot.scale_quality_flags == COFFEE_SHOT_SCALE_QUALITY_TARE);
    assert(shot.has_scale_baseline && !shot.scale_baseline_weight_cg &&
           shot.scale_baseline_start_us > shot.start_monotonic_us);
    assert(shot.has_final_yield && shot.final_yield_cg == 3600);
    assert(shot.recipe.revision == 1 && shot.recipe.pump_strength_percent == 75);
    assert(!strcmp(shot.identity.runtime_id, "a") &&
           !strcmp(shot.identity.profile_revision, PROFILE_REVISION) &&
           !strcmp(shot.identity.firmware_revision, "firmware"));

    // Losing the selected row must fail the whole restore, leaving
    // the machine's last published program intact until retry.
    auto *catalogue = static_cast<sqlite3 *>(coffee_shot_store_test_db(&db));
    assert(sqlite3_exec(catalogue, "DELETE FROM selected_recipe", nullptr, nullptr, nullptr) == SQLITE_OK);
    stage_count = 0;
    coffee_shot_store_close(&db);
    assert(!initialize_shot_store(storage, true));
    assert(!db.ready && storage.retry_at_us == now_us() + 5000000ULL &&
           storage_status().shot_store_state == 2 && strstr(storage_status().shot_store_error, "selected recipe read failed"));
    assert(!stage_count && boot_nvs::writes.size() == confirmed_at);
    const auto retained = replay_recipe();
    assert(retained.revision == 2 && retained.pump_strength_percent == 65);
    printf("REPLAY shot_revision=%u selected_revision=%u "
           "delayed_ack=%u%% delay_us=%llu final_ack=%u%% "
           "sync_failures=%u saved_yield=%.2fg\n",
           unsigned(shot.recipe.revision), unsigned(retained.revision),
           unsigned(replay_dimmer::delayed_ack),
           static_cast<unsigned long long>(replay_dimmer::delay_us), unsigned(acknowledged),
           unsigned(sync_failures), shot.final_yield_cg / 100.0);
    return true;
}
