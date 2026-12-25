#include "touch_event_ring.h"

#include <assert.h>
#include <stdio.h>

static unsigned tick, commits, first, wakes, pauses;
extern bool coffee_test_take_button(void);
extern void coffee_panel_power(bool awake);

extern bool coffee_rotation_open_locked(uint8_t, int, int);
extern uint8_t coffee_rotation_request_locked(uint8_t, bool);
extern bool coffee_rotation_init_locked(uint8_t, bool);
static bool locked;
void coffee_slot_lock(bool enter) { assert(enter != locked); locked = enter; }
uint64_t coffee_slot_clock(void) { assert(!locked); return tick * 20000U; }
void coffee_data_plane_control_owner_wake_ui(void) {
    // Neither the wake gesture nor a release across rotation may click.
    assert(!locked && (tick == 6 || tick == 11));
    coffee_touch_event_batch_t batch;
    assert(coffee_touch_read_locked(true, commits, 1, &batch));
    assert(batch.count == 1 && batch.events[0].at_us == tick * 20000U);
    ++commits;
}

void coffee_startup_diagnostics_worker(const char *stage, const char *task,
        const char *status, const char *error) {
    assert(!locked && !strcmp(task, "touch") && !error);
    if (!tick) {
        assert(!strcmp(stage, "touch_task_enter") && !strcmp(status, "enter"));
    } else {
        assert(tick == 2 && !strcmp(stage, "touch_first_sample_returned"));
        assert(!strcmp(status, "ok"));
        ++first;
    }
}

uint32_t coffee_touch_ticks(void) {
    assert(!locked);
    return 40;
}

bool coffee_touch_delay(uint32_t *last, uint32_t period_ms) {
    assert(!locked && *last == 40 + tick * 20 && period_ms == 20);
    *last += period_ms;
    if (coffee_test_take_button()) {
        assert(tick == 2 || tick == 5);
        ++wakes;
        assert(!coffee_test_take_button());
    }
    if (++tick == 2) assert(coffee_rotation_open_locked(1, 320, 240));
    if (tick == 8) assert(coffee_rotation_request_locked(0, true));
    return tick != 12;
}

void coffee_touch_pause(uint32_t timeout_ms) {
    assert(!locked && timeout_ms == 20 && tick == 8 && pauses < 2);
    if (++pauses == 2) assert(coffee_rotation_request_locked(1, true));
}

void coffee_touch_sample(coffee_touch_sample_t *sample) {
    assert(!locked && tick >= 2 && tick != 8);
    coffee_panel_power(tick > 2);
    *sample = (coffee_touch_sample_t){
        .touch_count = tick == 5 || tick == 10 ? 0 : (tick == 11 ? 2 : 1),
        .pressed = tick == 2 || tick == 6,
        .was_pressed = tick == 2 || tick == 6,
        .was_released = tick == 4 || tick == 9,
        .center_button = tick == 5,
    };
}

int main(void) {
    assert(coffee_rotation_init_locked(1, false));
    coffee_touch_task(NULL);
    assert(commits == 2 && first == 1 && wakes == 2 && pauses == 2);

    for (int i = 0; i < 40; ++i) {
        coffee_touch_event_t event = {0};
        event.at_us = 1000U + (uint64_t)i * 20000U;
        event.sample.x = (int16_t)i;
        event.sample.y = 239;
        event.sample.distance_x = (int16_t)(i - 3);
        event.sample.touch_count = 1;
        event.sample.pressed = 1;
        event.sample.was_pressed = i == 0;
        assert(coffee_touch_store_locked(&event));
    }

    coffee_touch_event_batch_t batch = {0};
    assert(coffee_touch_read_locked(true, 0, 16, &batch));
    assert(batch.newest_sequence == 42);
    assert(batch.lost == 10);
    assert(batch.count == 16);
    assert(batch.events[0].sequence == 11);
    assert(batch.events[0].sample.x == 8);
    assert(batch.events[0].at_us == 161000U);
    assert(batch.events[15].sequence == 26);

    assert(coffee_touch_read_locked(true, 26, 16, &batch));
    assert(batch.lost == 0);
    assert(batch.count == 16);
    assert(batch.events[0].sequence == 27);
    assert(batch.events[15].sequence == 42);
    assert(batch.events[15].sample.pressed == 1);

    assert(coffee_touch_read_locked(true, 1, 2, &batch));
    assert(batch.lost == 9);
    assert(batch.count == 2);
    assert(batch.events[0].sequence == 11);
    assert(batch.events[1].sequence == 12);
    assert(!coffee_touch_read_locked(true, 0, 0, &batch));
    assert(!coffee_touch_read_locked(false, 0, 16, &batch));
    assert(!coffee_touch_read_locked(true, 0, 17, &batch));
    assert(!coffee_touch_read_locked(true, 0, 16, NULL));
    puts("touch event ring: bounded sequence and loss accounting passed");
    return 0;
}
