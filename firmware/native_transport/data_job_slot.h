#ifndef COFFEE_DATA_JOB_SLOT_H
#define COFFEE_DATA_JOB_SLOT_H

#include "data_plane.h"

// Only host fixtures can seed a directory slot directly. The workspace
// reads receipts through data_plane.h on both host and device.
extern "C" {
#ifndef ESP_PLATFORM
uint32_t coffee_job_fixture(uint8_t kind, uint8_t state);
void coffee_job_counter(uint32_t next);
// The host supplies a completed JSON page. Delivery takes its own lock.
void coffee_job_json(uint32_t id, const char *json,
                     const coffee_job_delivery_t *reply, uint32_t capacity);
#endif
}

#endif
