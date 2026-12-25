#pragma once
#include "data_plane.h"
#include <cassert>
#include <cstring>

// The production startup owner requests a single, boot-lifetime PSRAM
// block. Poison its contents to exercise the in-place initialization.
extern "C" bool coffee_test_start_events();
extern "C" void *coffee_slot_alloc(uint32_t length) {
    alignas(8) static uint8_t bytes[sizeof(coffee_machine_event_ring_t)];
    static bool allocated;
    assert(!allocated && length == sizeof(bytes));
    allocated = true;
    return memset(bytes, 0xa5, sizeof(bytes));
}
