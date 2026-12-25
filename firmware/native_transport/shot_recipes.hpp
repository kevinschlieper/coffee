#pragma once

#include "recipe_book.h"

extern "C" {
void coffee_cycle_event(CoffeeCycle *, coffee_brew_input_t *, void *,
    const coffee_recipe_event_t *, const coffee_profile_trace_entry_t *, const char *);
bool coffee_cycle_drain(CoffeeCycle *, coffee_brew_input_t *, void *);
void coffee_cycle_recover(CoffeeCycle *, coffee_brew_input_t *, void *);
}

#ifndef ESP_PLATFORM
class ShotRecipes;
static_assert(COFFEE_SHOT_STOP_REASON_BYTES == 64, "terminal reason ABI");

extern "C" {
#ifdef COFFEE_RECIPE_FIXTURE
coffee_recipe_slot_t *coffee_recipes_seed_slot(ShotRecipes *, uint8_t);
coffee_recipe_status_t *coffee_recipes_seed_status(ShotRecipes *);
bool coffee_recipes_seed_request(ShotRecipes *, coffee_recipe_event_t *);
#endif
const coffee_recipe_slot_t *coffee_recipes_slot(const ShotRecipes *, uint8_t);
const coffee_recipe_status_t *coffee_recipes_status(const void *);
void coffee_recipes_select(const coffee_shot_recipe_t *, const coffee_profile_program_t *);
void coffee_recipes_publish(ShotRecipes *, const coffee_brew_pump_decision_status_t *, uint64_t, uint64_t);
}

// The host may also exercise slots independently from the live machine.
class alignas(8) ShotRecipes {
    unsigned char storage[COFFEE_BOOK_STORAGE_BYTES] = {};
public:
    ShotRecipes() = default;
    ShotRecipes(const ShotRecipes &) = delete;
    ShotRecipes &operator=(const ShotRecipes &) = delete;

#ifdef COFFEE_RECIPE_FIXTURE
    coffee_recipe_slot_t &seed_selected() { return *coffee_recipes_seed_slot(this, 0); }
    coffee_recipe_slot_t &seed_requested() { return *coffee_recipes_seed_slot(this, 1); }
    coffee_recipe_slot_t &seed_live() { return *coffee_recipes_seed_slot(this, 2); }
    coffee_recipe_status_t &seed_status() { return *coffee_recipes_seed_status(this); }
#endif
    const coffee_recipe_slot_t &selected() const { return *coffee_recipes_slot(this, 0); }
    const coffee_recipe_slot_t &requested() const { return *coffee_recipes_slot(this, 1); }
    const coffee_recipe_slot_t &live() const { return *coffee_recipes_slot(this, 2); }
    const coffee_recipe_status_t &status() const { return *coffee_recipes_status(storage); }
};
#endif
