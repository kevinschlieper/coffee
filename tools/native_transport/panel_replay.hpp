#pragma once
#include "replay_task.h"
#include "display_chart.h"
#include "display_timing.h"
#include "display_projection.h"
#include "touch_event_ring.h"

// The scheduler steps the real tasks at their RTOS waits. Only the M5,
// Wi-Fi and wall-clock operations below are supplied by the host.
namespace panel_replay {
using coffee_display_timing::Operation;
using coffee_display_timing::Exchange;
static replay_task_t panel, touch;
enum { DELAY = 1, PAUSE };
static unsigned signals, frames, blanks, fills;
static coffee_touch_event_t input;
static coffee_display_projection_t projection;
static coffee_display_layout_t layout;
static coffee_display_scratch_t scratch;
static uint8_t wifi;
static coffee_canvas_t surface;

extern "C" uint32_t coffee_touch_ticks() { return 0; }
extern "C" bool coffee_touch_delay(uint32_t *tick, uint32_t period) {
    assert(period == 20);
    *tick += period;
    return replay_park(&touch, DELAY);
}
extern "C" void coffee_touch_pause(uint32_t timeout) {
    assert(timeout == 20 && replay_park(&touch, PAUSE));
}
extern "C" void coffee_touch_signal(void *task) {
    assert(task == &touch_started);
    ++signals;
}
extern "C" void coffee_touch_sample(coffee_touch_event_t *event) { *event = input; }
extern "C" int64_t coffee_display_wall() { return 1735689600; }
extern "C" bool coffee_display_wifi(void *network) {
    assert(network == &wifi);
    return false;
}
extern "C" void coffee_display_primitive(void *ctx, const coffee_display_ui_command_t *command) {
    assert(ctx == &panel && command->opcode == COFFEE_DISPLAY_UI_FILL_SCREEN);
    ++fills;
}
static int mark(void *ctx, const coffee_chart_mark_t *, const char *) {
    assert(ctx == &panel);
    return 0;
}

static void *service(void *workspace, Exchange *turn) {
    assert(!workspace || workspace == &panel);
    switch (turn->operation) {
    case Operation::Open:
    case Operation::Configure: {
        coffee_display_geometry_t geometry;
        assert(coffee_display_geometry_for_rotation(turn->orientation.requested, &geometry));
        turn->orientation.width = geometry.width;
        turn->orientation.height = geometry.height;
        break;
    }
    case Operation::Workspace:
        coffee_display_model_init(&projection.model);
        return &panel;
    case Operation::Allocate:
        turn->projection = &projection;
        turn->layout = &layout;
        turn->scratch = &scratch;
        turn->network = &wifi;
        surface = {&panel, mark, nullptr, (uint16_t)turn->orientation.width,
                   (uint16_t)turn->orientation.height};
        turn->result = true;
        break;
    case Operation::Speaker: turn->result = false; break;
    case Operation::Delay:
        assert(turn->period_ms == 200);
        if (!replay_park(&panel, DELAY)) return nullptr;
        break;
    case Operation::Inputs: turn->surface = &surface; break;
    case Operation::Clock: turn->utc = coffee_display_wall(); break;
    case Operation::LockUi: turn->result = coffee_layout_lock(false); break;
    case Operation::UnlockUi: coffee_layout_unlock(); break;
    case Operation::Present: ++frames; break;
    case Operation::PushBlank: ++blanks; break;
    case Operation::Capture: case Operation::Rebase: case Operation::Clear:
    case Operation::Sleep: case Operation::Wake: break;
    default: abort();
    }
    return workspace;
}
static void display_entry() {
    coffee_display_timing::Driver driver = {service};
    coffee_display_timing::coffee_display_task(&driver);
}
static void touch_entry() { coffee_touch_task(nullptr); }

static void publish(uint32_t generation) {
    coffee_display_ui_command_t command = {};
    command.opcode = COFFEE_DISPLAY_UI_FILL_SCREEN;
    assert(coffee_data_plane_display_ui_submit_for_geometry(&command, 1, nullptr, generation));
    const auto prior = frames;
    replay_step(&panel, DELAY);
    assert(frames == prior + 1 && fills == frames);
}
static coffee_touch_event_batch_t read(uint32_t after) {
    coffee_touch_event_batch_t batch = {};
    assert(coffee_data_plane_touch_events(after, 4, &batch));
    return batch;
}
static void start() {
    assert(display_started && touch_started && !touch_milestones);
    replay_start(&touch, touch_entry, DELAY);
    replay_step(&touch, DELAY);
    assert(touch_milestones == 1); // No M5 sample until the panel opens.
    replay_start(&panel, display_entry, DELAY);
    assert(panel_milestones == 3);
}
static void rotate_during_shot(const char *id) {
    const auto before = read(0);
    assert(before.display_rotation == 1 && !before.count);
    publish(before.display_geometry_generation);
    assert(projection.recipe.revision == 1 && !strcmp(projection.recipe.id, id));
    input = {};
    input.x = 57;
    input.y = 121;
    input.was_pressed = input.pressed = input.touch_count = 1;
    replay_step(&touch, DELAY);
    auto pressed = read(0);
    assert(touch_milestones == 2 && pressed.count == 1 && pressed.events[0].x == 57 &&
           pressed.events[0].at_us == now_us() && pressed.events[0].display_rotation == 1);
    assert(coffee_data_plane_display_rotation_request(0));
    // The panel has no pause acknowledgement yet.
    replay_step(&panel, DELAY);
    assert(!blanks);
    replay_step(&touch, PAUSE);
    replay_step(&panel, DELAY);
    assert(blanks == 1 && signals);
    replay_step(&touch, DELAY);
    // Holding across the rotation must not click a control at the new coordinates.
    input.was_pressed = input.pressed = 0;
    input.was_released = input.was_clicked = 1;
    replay_step(&touch, DELAY);
    input = {};
    replay_step(&touch, DELAY);
    auto after = read(0);
    assert(!after.count && !after.display_rotation && after.display_width == 240 &&
           after.display_height == 320 && after.display_geometry_generation != before.display_geometry_generation);
    coffee_display_ui_command_t stale = {};
    stale.opcode = COFFEE_DISPLAY_UI_FILL_SCREEN;
    assert(!coffee_data_plane_display_ui_submit_for_geometry(&stale, 1, nullptr, before.display_geometry_generation));
    publish(after.display_geometry_generation);
}
static void after_attach() {
    assert(!coffee_data_plane_display_ui_wake("a", 30));
    assert(coffee_data_plane_display_ui_wake("b", 30));
    replay_step(&panel, DELAY);
    input.touch_count = input.was_pressed = input.pressed = 1;
    input.x = 72;
    input.y = 266;
    replay_step(&touch, DELAY);
    const auto batch = read(1);
    assert(batch.count == 1 && batch.newest_sequence == 2 && batch.events[0].sequence == 2 &&
           !batch.events[0].display_rotation && batch.events[0].y == 266 &&
           batch.events[0].display_geometry_generation == batch.display_geometry_generation);
}
static void finish() {
    // The press at sequence two remains in the ring. Hold and drag
    // through three overwrites and check both the cursor and the payload.
    input.was_pressed = 0;
    for (int i = 0; i < COFFEE_TOUCH_EVENT_CAPACITY + 2; ++i) {
        g_now_us += 20000;
        input.x = 73 + i;
        replay_step(&touch, DELAY);
    }
    const auto history = read(1);
    assert(history.lost == 3 && history.count == 4 && history.events[0].x == 75 &&
           history.events[0].sequence == 5 && history.newest_sequence == COFFEE_TOUCH_EVENT_CAPACITY + 4);
    assert(storage_status().touch_events_overwritten == history.lost);
    replay_stop(&touch);
    replay_stop(&panel);
}
}
