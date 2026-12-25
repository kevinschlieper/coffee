#pragma once
#include <stdint.h>

// Only Rust knows the queue representation and the PSRAM owner layout.
#include <stddef.h>
#ifndef ESP_PLATFORM
extern "C" size_t coffee_telemetry_item_bytes();
extern "C" size_t coffee_telemetry_bytes();
#endif
extern "C" void coffee_telemetry_task(void *context);

// Only the two immutable buffer sizes cross the task entry boundary.
// Rust transfers the allocated workspace separately.
struct StorageLayout {
    uint32_t bytes, query;
};
extern "C" void coffee_storage_task(void *layout);
#ifndef ESP_PLATFORM
extern "C" void *coffee_test_storage_pending();
extern "C" bool coffee_storage_test_drain(void *, bool);
extern "C" bool coffee_storage_test_query(void *);
extern "C" bool coffee_storage_test_loss(void *);
#endif
