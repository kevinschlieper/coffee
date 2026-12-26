#pragma once

#include "pump_flow_debug.h"
#include "pressure_sensor.h"

#ifdef __cplusplus
extern "C" void coffee_pump_task(void *unused);
#endif

#define COFFEE_DIMMER_INSTALL 23U
#define COFFEE_DIMMER_ROUTE 24U
#define COFFEE_DIMMER_FLUSH 25U
#define COFFEE_DIMMER_DELETE 26U
#define COFFEE_DIMMER_TX 27U
#define COFFEE_DIMMER_RX 28U

typedef struct {
    uint8_t flags;
    uint8_t expander;
    uint8_t battery;
    uint8_t ts[2];
} coffee_pump_power_t;
