#pragma once
#include "data_plane.h"
struct PumpOwner;
struct BrewObservationOwner;
class ShotRecipes;

// Initial conditions and observations for single-threaded component
// traces. References refer to the real machine between synchronous steps.
extern "C" {
PumpOwner *coffee_test_pump();
ShotRecipes *coffee_test_recipes();
BrewObservationOwner *coffee_test_observations();
coffee_data_plane_status_t *coffee_test_status();
coffee_machine_snapshot_t *coffee_test_machine_snapshot();
}
[[maybe_unused]] static auto &s_pump = *coffee_test_pump();
[[maybe_unused]] static auto &s_recipes = *coffee_test_recipes();
[[maybe_unused]] static auto &s_brew_observations = *coffee_test_observations();
[[maybe_unused]] static auto &s_status = *coffee_test_status();
[[maybe_unused]] static auto &s_snapshot = *coffee_test_machine_snapshot();
