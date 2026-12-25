#ifndef COFFEE_TOUCH_EVENT_RING_H
#define COFFEE_TOUCH_EVENT_RING_H

#include <stdbool.h>
#include <stdint.h>
#include <string.h>

#define COFFEE_TOUCH_EVENT_CAPACITY 32
#define COFFEE_TOUCH_EVENT_BATCH_MAX 16

// The board supplies only one sample. The Rust task stamps and publishes it.
typedef struct {
    int16_t x;
    int16_t y;
    int16_t distance_x;
    int16_t distance_y;
    uint8_t touch_count;
    uint8_t pressed;
    uint8_t was_pressed;
    uint8_t was_released;
    uint8_t was_clicked;
    uint8_t center_button;
} coffee_touch_sample_t;

typedef struct {
    uint32_t sequence;
    uint64_t at_us;
    coffee_touch_sample_t sample;
    uint8_t display_rotation;
    uint32_t display_geometry_generation;
} coffee_touch_event_t;

typedef struct {
    uint32_t newest_sequence;
    uint32_t lost;
    uint8_t display_rotation;
    uint16_t display_width;
    uint16_t display_height;
    uint32_t display_geometry_generation;
    uint8_t count;
    coffee_touch_event_t events[COFFEE_TOUCH_EVENT_BATCH_MAX];
} coffee_touch_event_batch_t;

#ifdef __cplusplus
extern "C" {
#endif
void coffee_touch_task(void *argument);

#ifndef __XTENSA__
#define COFFEE_TOUCH_IO_PAUSED 2U
void coffee_test_install_touch(void *task);
void coffee_test_touch_commit(coffee_touch_event_t *event);
// All history access is serialized with the published display geometry.
bool coffee_touch_store_locked(const coffee_touch_event_t *event);
bool coffee_touch_read_locked(bool available, uint32_t after, uint8_t limit,
                              coffee_touch_event_batch_t *batch);
#endif
#ifdef __cplusplus
}
#endif

#endif
