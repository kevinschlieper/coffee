#pragma once
#include "brew_pump_decision.hpp"
#include "brew_observations.hpp"
#include "shot_recipes.hpp"
#include <cassert>

// Synchronous port for isolated command, wire and calibration witnesses.
#include "machine_fixture.hpp"
static bool pump_locked;
extern "C" void coffee_brew_enter() {
    assert(!pump_locked);
    pump_locked = true;
}
extern "C" void coffee_brew_leave() {
    assert(pump_locked);
    pump_locked = false;
}
