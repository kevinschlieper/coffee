/* Included by the single native display owner, after its drawing helpers. */
#include "display_projection.h"

struct DisplayRenderState : coffee_display_projection_t {
    coffee_display_layout_t layout;
    coffee_display_scratch_t scratch;
    wifi_ap_record_t network;
};

extern "C" int64_t coffee_display_wall(void) { return time(nullptr); }

extern "C" const ShotRecipes *coffee_display_recipes_locked(uint64_t *live_start) {
    *live_start = s_status.shot_live.start_monotonic_us;
    return &s_recipes;
}

#include "display_canvas.hpp"

extern "C" void coffee_display_primitive(void *opaque, const coffee_display_ui_command_t *command) {
    display_ui_apply(*static_cast<M5Canvas *>(opaque), *command);
}

#ifndef ESP_PLATFORM
// Isolated host render cases use the same Rust composition path as the worker.
void display_refresh_model(DisplayRenderState &state) {
    coffee_display_refresh(&state, &state.network);
}
extern "C" uint64_t coffee_test_render(const coffee_display_projection_t *,
    coffee_display_scratch_t *, const coffee_display_ui_command_t *, size_t,
    const coffee_display_ui_graph_t *, coffee_canvas_t *);

uint64_t display_frame_signature(const coffee_display_ui_command_t *commands, size_t count,
    const coffee_display_ui_graph_t *graph, DisplayRenderState &state) {
    return coffee_test_render(&state, &state.scratch, commands, count, graph, nullptr);
}
void display_retained_apply(M5Canvas &canvas, const coffee_display_ui_command_t *commands,
    size_t count, const coffee_display_ui_graph_t *graph, DisplayRenderState &state) {
    auto surface = display_surface(canvas);
    coffee_test_render(&state, &state.scratch, commands, count, graph, &surface);
}
#endif
