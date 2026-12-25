#pragma once
#include "recipe_book.h"
#include "telemetry_fixture.hpp"
#include <cstring>

extern "C" void coffee_test_telemetry_install(void *);
extern "C" void *coffee_test_telemetry_queue();
extern "C" size_t coffee_telemetry_item_bytes();
// Only Rust constructs, matches and inspects a message. The host queue
// copies exactly the same number of bytes as the RTOS queue.
struct alignas(8) TelemetryInput {
    unsigned char bytes[320];
    void copy(const void *item) {
        const size_t n = coffee_telemetry_item_bytes();
        assert(n && n <= sizeof(bytes));
        memcpy(bytes, item, n);
    }
};
extern "C" void coffee_test_dispatch(TelemetryState *, const TelemetryInput &);
extern "C" void coffee_test_scale_loss(TelemetryState *);
extern "C" void coffee_test_pressure_loss(TelemetryState *);
extern "C" void coffee_test_idle(TelemetryState *, uint64_t);
extern "C" uint32_t coffee_test_quality(const TelemetryInput &);
extern "C" const coffee_recipe_event_t *coffee_test_recipe_event(const TelemetryInput &);
