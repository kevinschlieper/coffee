#ifndef COFFEE_PUMP_STRENGTH_STATE_H
#define COFFEE_PUMP_STRENGTH_STATE_H

// Host replay inspects the individual phases of the Rust owner.
#ifndef ESP_PLATFORM
#include "coffee_text.h"
#include <stdbool.h>
#include <stdio.h>
#include <stdint.h>
#include <string.h>

#include "shot_store.h"
#include "pump_commands.h"
#include "pump_strength_status.h"
#include "pump_flow_controller.hpp"

#include "preinfusion_controller.hpp"
// The host comparison harness also inspects the legacy field layout.
typedef struct {
    uint32_t idle_generation;
    uint32_t desired_generation;
    uint32_t selected_recipe_revision;
    uint32_t pending_recipe_revision;
    uint32_t flow_revision;
    uint32_t flow_shot_revision;
    uint8_t worker_available;
    uint8_t shot_active;
    uint8_t selected_percent;
    uint8_t shot_recipe_percent;
    uint8_t pending_override;
    uint8_t pending_percent;
    uint8_t idle_request_valid;
    uint8_t idle_apply_pending;
    uint8_t active_override;
    uint8_t active_override_percent;
    uint8_t steam_mode;
    uint8_t brew_flush_override;
    uint8_t brew_flush_restore_percent;
    uint8_t set_ack_uncertain;
    uint8_t recovery_pending;
    uint8_t desired_valid;
    uint8_t desired_percent;
    uint8_t acknowledged_valid;
    uint8_t acknowledged_percent;
    uint8_t readiness;
    uint8_t frequency_valid;
    uint8_t frequency_hz;
    uint8_t calibration_ready;
    uint8_t reset_once;
    uint8_t interface_request_pending;
    uint8_t interface_request_active;
    uint8_t interface_request_mode;
    uint8_t interface_request_cancelled;
    uint8_t interface_switch_issued;
    uint32_t interface_request_idle_generation;
    uint8_t flow_enabled;
    uint16_t flow_delay_ms;
    coffee_pump_flow_settings_t flow_settings;
    uint8_t startup_calibration_state;
    uint8_t startup_calibration_valid;
    uint8_t startup_calibration_frequency_valid;
    uint8_t startup_calibration_frequency_hz;
    uint8_t startup_calibration_get_valid;
    uint8_t startup_calibration_get_percent;
    coffee_pump_flow_controller_t flow;
    coffee_preinfusion_controller_t preinfusion;
    char selected_recipe_id[COFFEE_SHOT_ID_BYTES];
    char pending_recipe_id[COFFEE_SHOT_ID_BYTES];
    char shot_id[COFFEE_SHOT_ID_BYTES];
    char error[COFFEE_PUMP_STRENGTH_ERROR_BYTES];
    char startup_calibration_error[COFFEE_PUMP_STRENGTH_ERROR_BYTES];
} coffee_pump_strength_state_t;

static_assert(sizeof(coffee_pump_strength_state_t) == 536 &&
              offsetof(coffee_pump_strength_state_t, flow) == 104 &&
              offsetof(coffee_pump_strength_state_t, shot_id) == 434, "Pump publication layout");

static inline void coffee_pump_strength_next_generation(uint32_t *generation) {
    if (generation == nullptr) return;
    ++*generation;
    if (*generation == 0) *generation = 1;
}

static inline bool coffee_pump_strength_copy_id(
    char destination[COFFEE_SHOT_ID_BYTES], const char *source) {
    if (destination == nullptr || source == nullptr || source[0] == '\0')
        return false;
    size_t length = 0;
    while (length < COFFEE_SHOT_ID_BYTES && source[length] != '\0') ++length;
    if (length == 0 || length >= COFFEE_SHOT_ID_BYTES) return false;
    memcpy(destination, source, length + 1);
    return true;
}

extern "C" {
void coffee_pump_view(const coffee_pump_strength_state_t *, coffee_drive_view_t *,
    char * = nullptr, coffee_shot_preinfusion_t * = nullptr,
    coffee_drive_inlet_t * = nullptr, coffee_pump_flow_settings_t * = nullptr);
void coffee_pump_initialize(coffee_pump_strength_state_t *);
int32_t coffee_pump_receipt(coffee_pump_strength_state_t *, uint8_t,
                            coffee_pump_turn_t *, bool idle = false);
}

static inline coffee_drive_view_t pump_view(const coffee_pump_strength_state_t &state,
    char *id = nullptr, coffee_shot_preinfusion_t *pre = nullptr,
    coffee_pump_flow_settings_t *settings = nullptr) {
    coffee_drive_view_t view;
    coffee_pump_view(&state, &view, id, pre, nullptr, settings);
    return view;
}

static inline void coffee_pump_strength_init(
    coffee_pump_strength_state_t *state) {
    if (state) coffee_pump_initialize(state);
}

static inline void coffee_pump_strength_worker_available(
    coffee_pump_strength_state_t *state, bool available,
    const char *error = nullptr) {
    if (!state) return;
    coffee_pump_turn_t t = {};
    t.state = available;
    coffee_text_copy(t.error, sizeof(t.error), error ? error : "");
    coffee_pump_receipt(state, COFFEE_DIMMER_AVAILABLE, &t);
}

extern "C" {
bool coffee_pump_strength_interface_request(
    coffee_pump_strength_state_t *state, uint8_t mode,
    uint32_t expected_idle_generation);
void coffee_pump_strength_interface_preempt_for_shot(
    coffee_pump_strength_state_t *state);
bool coffee_pump_strength_brew_flush_set(
    coffee_pump_strength_state_t *state, bool active);
bool coffee_pump_strength_update_steam_mode(
    coffee_pump_strength_state_t *state, bool active);
bool coffee_pump_strength_select_recipe(
    coffee_pump_strength_state_t *state, const char *recipe_id,
    uint32_t revision, uint32_t percent);
bool coffee_pump_strength_begin_shot(
    coffee_pump_strength_state_t *state, const char *shot_id,
    const char *recipe_id, uint32_t recipe_revision, uint32_t recipe_percent,
    float target_output_g = 0.0f, float target_time_s = 0.0f,
    bool preinfusion_enabled = false, uint8_t preinfusion_start_percent = 30,
    uint16_t preinfusion_target_pressure_mbar = 3000,
    float bloom_duration_s = 5.0f, uint64_t shot_start_us = 0,
    float pressurized_bloom_duration_s = 0.0f);
bool coffee_pump_strength_preinfusion_observe(
    coffee_pump_strength_state_t *state, uint64_t now_us,
    bool pressure_valid, bool pressure_fresh,
    int32_t filtered_pressure_mbar, float bloom_duration_s,
    float pressurized_bloom_duration_s = 0.0f);
bool coffee_pump_strength_preinfusion_set_drive(
    coffee_pump_strength_state_t *state, uint32_t percent);
bool coffee_pump_strength_override(
    coffee_pump_strength_state_t *state, uint32_t percent,
    const char *expected_shot_id, uint32_t expected_idle_generation);
bool coffee_pump_strength_reset(
    coffee_pump_strength_state_t *state, const char *expected_shot_id,
    uint32_t expected_idle_generation, uint64_t handback_us = 0);
bool coffee_pump_strength_end_shot(
    coffee_pump_strength_state_t *state, const char *expected_shot_id,
    uint32_t end_percent = COFFEE_PUMP_STRENGTH_DEFAULT_PERCENT);
bool coffee_pump_strength_flow_configure_settings(
    coffee_pump_strength_state_t *state,
    const coffee_pump_flow_settings_t *settings,
    uint32_t expected_revision);
bool coffee_pump_strength_flow_learning_promote(
    coffee_pump_strength_state_t *state, const char *ended_shot_id,
    uint32_t expected_flow_revision, uint32_t expected_shot_revision,
    const coffee_pump_flow_learning_state_t *learning);
}

static inline void coffee_pump_strength_startup_calibration_update(
    coffee_pump_strength_state_t *state, uint8_t calibration_state,
    bool frequency_valid, uint8_t frequency_hz, bool get_valid,
    uint8_t get_percent, const char *error) {
    if (!state) return;
    coffee_pump_turn_t t = {};
    t.state = calibration_state;
    t.frequency_valid = frequency_valid;
    t.frequency = frequency_hz;
    t.level_valid = get_valid;
    t.level = get_percent;
    coffee_text_copy(t.error, sizeof(t.error), error ? error : "");
    coffee_pump_receipt(state, COFFEE_DIMMER_STARTUP, &t);
}

static inline void coffee_pump_strength_set_error(
    coffee_pump_strength_state_t *state, const char *error) {
    if (!state) return;
    coffee_pump_turn_t t = {};
    coffee_text_copy(t.error, sizeof(t.error), error ? error : "");
    coffee_pump_receipt(state, COFFEE_DIMMER_CANCELLED, &t);
}

extern "C" bool coffee_pump_inspect_target(const coffee_pump_strength_state_t *,
                                           coffee_pump_turn_t *);
static inline bool coffee_pump_strength_target_snapshot(
    const coffee_pump_strength_state_t *state, uint8_t *percent,
    bool *shot_active, char shot_id[COFFEE_SHOT_ID_BYTES]) {
    coffee_pump_turn_t t = {};
    if (!state || !percent || !shot_active || !shot_id ||
        !coffee_pump_inspect_target(state, &t)) return false;
    *percent = t.receipt.percent;
    *shot_active = t.active != 0;
    memcpy(shot_id, t.shot_id, sizeof(t.shot_id));
    return true;
}

static inline void coffee_pump_strength_failure(
    coffee_pump_strength_state_t *state, const char *error) {
    if (!state || !error || strcmp(error, "set_no_ack") != 0) return;
    coffee_pump_turn_t t = {};
    coffee_pump_receipt(state, COFFEE_DIMMER_FAILED, &t);
}

static inline bool coffee_pump_strength_record_set_ack(
    coffee_pump_strength_state_t *state, uint32_t percent) {
    if (!state || percent > UINT8_MAX) return false;
    coffee_pump_turn_t t = {};
    t.receipt.percent = static_cast<uint8_t>(percent);
    return coffee_pump_receipt(state, COFFEE_DIMMER_ACK, &t);
}

static inline int coffee_pump_strength_interface_take(
    coffee_pump_strength_state_t *state, uint8_t *mode) {
    if (!state || !mode) return 0;
    coffee_pump_turn_t t = {};
    int result = coffee_pump_receipt(state, COFFEE_DIMMER_TAKE, &t);
    if (result == 1) *mode = t.mode;
    return result;
}

static inline void coffee_pump_strength_interface_finish(
    coffee_pump_strength_state_t *state) {
    coffee_pump_turn_t t = {};
    t.state = 1;
    if (state) coffee_pump_receipt(state, COFFEE_DIMMER_FINISH, &t);
}

static inline bool coffee_pump_strength_flow_configure(
    coffee_pump_strength_state_t *state, bool enabled, uint32_t delay_ms,
    uint32_t expected_revision) {
    if (state == nullptr || delay_ms > 5000U) return false;
    coffee_pump_flow_settings_t settings = state->flow_settings;
    settings.enabled = enabled ? 1U : 0U;
    settings.delay_ms = static_cast<uint16_t>(delay_ms);
    return coffee_pump_strength_flow_configure_settings(
        state, &settings, expected_revision);
}

extern "C" {
bool coffee_identity_bind_locked(const char *runtime,
    const char *profile, const char *firmware, const char *transport);
}

struct alignas(8) PumpOwner {
    // Native comparisons can seed specific receipts without a physical pump.
    coffee_pump_strength_state_t state = {};
    coffee_pump_flow_model_t model = {};
    coffee_pump_flow_learning_state_t prior = {};
    coffee_pump_flow_shot_fit_t fit = {};
    char completed[COFFEE_SHOT_ID_BYTES] = {};
    uint8_t initialized = 0, telemetry_ready = 0, worker_created = 0;
    uint32_t revision = UINT32_MAX, model_revision = 0, generation = 1;
    coffee_drive_stop_t stop = {};
};
static_assert(sizeof(PumpOwner) == 1288, "pump owner layout");
extern "C" {
void coffee_drive_init(PumpOwner *, coffee_pump_link_status_t *);
bool coffee_drive_worker_created(PumpOwner *, bool);
void coffee_drive_status(const PumpOwner *, coffee_pump_strength_status_t *);
}
#endif
#endif
