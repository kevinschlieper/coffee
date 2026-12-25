// Platform substitutions for the machine replay. The real radio
// lifecycle supplies telemetry readiness and admits brew timer events.
#include "scale_session.h"
#include "scale_manager.h"
#include "coffee_ble.h"
typedef struct { uint8_t type, val[6]; } ble_addr_t;
#include "bookoo_scale_discovery.h"
#include <string.h>

extern int64_t esp_timer_get_time(void);
static bool held, online;
void coffee_scale_lifecycle_enter(void) { assert(!held); held = true; }
void coffee_scale_leave(void) { assert(held); held = false; }
uint64_t coffee_scale_received_us(void) { assert(!held); return esp_timer_get_time(); }
bool coffee_scale_request_queue_ready(void) { assert(held); return online; }
bool coffee_scale_manager_ready(void) { assert(held); return online; }
void coffee_scale_signal_manager(void) { assert(!held); }

void replay_scale_connect(const uint8_t *address) {
    coffee_scale_lifecycle_reset_host();
    online = address != NULL;
    if (!online) return;
    ble_addr_t peer = { .type = 1 };
    memcpy(peer.val, address, 6);
    coffee_scale_lifecycle_enter();
    assert(coffee_scale_configure_locked(&peer));
    scale_connect_as(7, 1);
    coffee_scale_handles_locked(&(coffee_radio_handles_t){ .notify = 8, .command = 9, .cccd = 10 });
    assert(coffee_scale_ready_locked(99) == 10);
    coffee_scale_leave();
    coffee_ble_output_stop_snapshot_t view;
    assert(coffee_ble_output_stop_snapshot(&view));
    assert(view.ready && view.selected && view.connected && view.connection_generation == 1);
    assert(view.address_type == 1 && !memcmp(view.address, address, 6));
}
