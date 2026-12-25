#ifndef COFFEE_MACHINE_EVENT_SUBSCRIPTION_H
#define COFFEE_MACHINE_EVENT_SUBSCRIPTION_H

#include <stdbool.h>
#include <stdint.h>
#include <string.h>

#include "builtin_protocol.h"
#include "transport_core.h"

#define COFFEE_MACHINE_FILTER_FRAME   (1U << 0)
#define COFFEE_MACHINE_FILTER_SIGNAL  (1U << 1)
#define COFFEE_MACHINE_FILTER_CHANGE  (1U << 2)
#define COFFEE_MACHINE_FILTER_RISING  (1U << 3)
#define COFFEE_MACHINE_FILTER_FALLING (1U << 4)
#define COFFEE_MACHINE_FILTER_ALL     ((1U << 5) - 1U)

typedef enum {
    COFFEE_MACHINE_VIEW_ORIGINAL = 0,
    COFFEE_MACHINE_VIEW_OUTPUT = 1,
    COFFEE_MACHINE_VIEW_BOTH = 2,
    COFFEE_MACHINE_VIEW_COUNT = 3,
} coffee_machine_view_t;

typedef enum {
    COFFEE_SUBSCRIPTION_EVENT_SOURCE = 0,
    COFFEE_SUBSCRIPTION_EVENT_SYNTHETIC_GAP,
    COFFEE_SUBSCRIPTION_EVENT_FRAME,
    COFFEE_SUBSCRIPTION_EVENT_SIGNAL,
    COFFEE_SUBSCRIPTION_EVENT_CHANGE,
    COFFEE_SUBSCRIPTION_EVENT_RISING,
    COFFEE_SUBSCRIPTION_EVENT_FALLING,
} coffee_machine_subscription_event_kind_t;

typedef struct {
    uint8_t direction_mask;
    uint32_t signal_mask;
    uint8_t kind_mask;
    uint8_t view;
} coffee_machine_subscription_filter_t;

/* Caller-owned state: separate baselines for original and output views. */
typedef struct {
    uint32_t valid[2];
    uint32_t armed[2];
    uint32_t edge_open[2];
    int32_t values[2][COFFEE_BUILTIN_SIGNAL_COUNT];
} coffee_machine_subscription_baseline_t;

// A detached iterator is local to this binding call. No VM callback or
// pointer into the VM heap is stored in the machine.
typedef struct {
    uint32_t sequence;
    uint8_t source, view, ordinal, pending;
    int32_t previous;
    bool decoded;
} coffee_subscription_cursor_t;

// No pointers into the batch. The source index is unused for a synthetic gap.
typedef struct {
    uint8_t kind, view, signal_id, source;
    int32_t value, previous, sensor_adc;
    uint32_t lost, after_sequence;
    bool value_is_boolean, has_sensor_adc, has_previous;
} coffee_subscription_item_t;

int32_t coffee_subscription_next(const coffee_machine_event_batch_t *batch,
    const coffee_machine_subscription_filter_t *filter,
    coffee_machine_subscription_baseline_t *baseline,
    coffee_subscription_cursor_t *cursor, coffee_subscription_item_t *item);

#endif
