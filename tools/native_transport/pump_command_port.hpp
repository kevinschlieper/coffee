#pragma once
#include "brew_pump_decision.hpp"
#include "brew_observations.hpp"
#include "shot_recipes.hpp"
#include <cassert>

// Synchronous port for isolated command, wire and calibration witnesses.
static PumpOwner s_pump;
static ShotRecipes s_recipes;
static BrewObservationOwner s_brew_observations;
static coffee_data_plane_status_t s_status;
static bool pump_locked;
extern "C" void coffee_brew_enter(coffee_brew_access_t *access) {
    assert(!pump_locked);
    pump_locked = true;
    *access = {&s_pump, &s_recipes, &s_status.shot_live, &s_brew_observations};
}
extern "C" void coffee_brew_leave() {
    assert(pump_locked);
    pump_locked = false;
}
