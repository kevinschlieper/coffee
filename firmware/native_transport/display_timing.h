#ifndef COFFEE_DISPLAY_TIMING_H
#define COFFEE_DISPLAY_TIMING_H

#include <stddef.h>
#include <stdint.h>
#include <time.h>

namespace coffee_display_timing {

#ifndef ESP_PLATFORM
extern "C" void coffee_display_utc(int64_t seconds, char *text);
struct ScheduleClock;
extern "C" bool coffee_test_allows_sleep(ScheduleClock *, int64_t);
extern "C" int coffee_berlin_minute(int64_t now);
inline int berlin_minute(time_t now) { return coffee_berlin_minute(now); }
struct ScheduleClock {
    int64_t minute = -1;
    int32_t local = -1;
    bool allows_sleep(time_t now) {
        return coffee_test_allows_sleep(this, now);
    }
};
#endif

#ifndef ESP_PLATFORM
struct Input {
    uint64_t now, uart, requested_until;
    uint32_t generation, idle_ms;
    bool button, overlay, awake, stale;
};
extern "C" void coffee_panel_inputs_locked(Input *, uint64_t now);
#endif
enum class Operation : uint8_t {
    Open, Delay, Playing, Volume, StopSpeaker, StartSpeaker, Play, Configure, Allocate,
    Clear, PushBlank,
    Clock, Present, Sleep, Wake, Rebase, Button,
    Workspace, Release, Speaker, Abort
};
// Only the selected M5/FreeRTOS command and its result are shared.
struct Exchange {
    int64_t utc;
    Operation operation;
    bool result;
    uint8_t speaker_value;
    uint16_t period_ms;
    struct {
        uint8_t requested;
        int32_t width, height;
    } orientation;
    uint32_t last_frame;
    uint16_t storage_size;
    void *storage, *network, *surface;
};
static_assert(sizeof(Exchange) == (sizeof(void *) == 4 ? 48 : 64) &&
    offsetof(Exchange, operation) == 8 && offsetof(Exchange, storage_size) == 32,
    "panel exchange");
extern "C" void coffee_display_task(void *);
#ifndef ESP_PLATFORM
struct Driver {
    void *(*service)(void *, Exchange *);
};
extern "C" bool coffee_test_rotation(void *, const Driver *);
#endif

}  // namespace coffee_display_timing
#endif
