#ifndef COFFEE_BLE_H
#define COFFEE_BLE_H

#include <stdbool.h>
#include <stdint.h>

#include "bookoo_scale_timer.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    uint8_t selected;
    uint8_t connected;
    uint8_t ready;
    uint8_t sample_valid;
    uint8_t address_type;
    uint8_t address[6];
    uint32_t sample_generation;
    uint32_t connection_generation;
    uint32_t sample_sequence;
    uint64_t sample_received_us;
} coffee_ble_output_stop_snapshot_t;

#ifndef ESP_PLATFORM
bool coffee_ble_output_stop_snapshot(
    coffee_ble_output_stop_snapshot_t *snapshot);
#endif

#ifdef __cplusplus
}
#endif

#endif
