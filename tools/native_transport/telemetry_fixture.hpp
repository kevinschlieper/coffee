#pragma once
#include <cassert>
#include "data_plane.h"
#include "brew_runtime.h"
#include "brew_observations.hpp"
#include "bookoo_scale_timer.h"
#include "shot_recorder.h"
#include "pump_strength_state.hpp"

// Inspectable task memory for synchronous host traces. The Rust owner
// verifies this layout before the first operation on each allocation.
extern "C" bool coffee_test_telemetry_layout(size_t, size_t, size_t);
struct TelemetryState {
    CoffeeMeter meter;
    CoffeeFrames frames;
    coffee_brew_status_t thermal_brew_status = {};
    coffee_drive_inlet_t thermal_flow = {};
    coffee_bookoo_timer_phase_observer_t bookoo_timer_phase = {};
    coffee_brew_input_t brew_input = {};
    CoffeeCycle cycle{};
    coffee_shot_live_summary_t live = {};
    coffee_stop_input_snapshot_t stop = {};
    coffee_pressure_status_t flow_pressure_candidate = {};
    coffee_machine_snapshot_t snapshot = {};
    CoffeeShotRecorder shot_recorder{};
    TelemetryState() {
        assert(coffee_test_telemetry_layout(sizeof(*this), offsetof(TelemetryState, cycle),
                                          offsetof(TelemetryState, shot_recorder)));
    }
};

inline bool telemetry_machine_stop_observed(const TelemetryState *state,
                                           const coffee_shot_live_summary_t *live) {
    return coffee_cycle_stop(&state->cycle, &state->brew_input, live->start_monotonic_us);
}
