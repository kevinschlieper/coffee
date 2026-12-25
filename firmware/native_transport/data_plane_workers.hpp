#pragma once
#include <stdint.h>

// Only Rust knows the queue representation and the PSRAM owner layout.
#include <stddef.h>
extern "C" size_t coffee_telemetry_item_bytes();
extern "C" size_t coffee_telemetry_bytes();
extern "C" void coffee_telemetry_task(void *context);

// The task consumes the allocation once. The two capacities are
// checked against the Rust views before any slot is borrowed.
struct StorageDriver {
    uint32_t bytes, query;
    void *context;
};
extern "C" void coffee_storage_task(void *driver);
#ifndef ESP_PLATFORM
extern "C" bool coffee_storage_test_drain(void *, bool);
extern "C" bool coffee_storage_test_query(void *);
extern "C" bool coffee_storage_test_loss(void *);
#endif
