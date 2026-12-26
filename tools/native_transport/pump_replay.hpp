#pragma once
#include "pump_port.hpp"

// The fake device responds on the wire. The real worker takes a target,
// waits for the ACK, accounts for its generation and chooses the next SET.
static coffee_pump_strength_status_t replay_pump() {
    coffee_pump_strength_status_t state = {};
    assert(coffee_data_plane_pump_strength_status(&state));
    return state;
}
namespace replay_dimmer {
static const char *shot;
static unsigned writes;
static uint32_t replacement;
static uint8_t level;
static bool ack, payload;

static int32_t serial(uint8_t op, const uint8_t *bytes, uint32_t arg) {
    switch (op) {
    case COFFEE_DIMMER_INSTALL:
    case COFFEE_DIMMER_ROUTE:
    case COFFEE_DIMMER_FLUSH:
    case COFFEE_DIMMER_DELETE:
        assert(!ack && !payload);
        return 1;
    case COFFEE_DIMMER_TX:
        assert(!ack && !payload && arg >= 3 && bytes[0] == 2 && !bytes[2]);
        ack = true;
        if (arg == 3 && bytes[1] == 'G') {
            payload = true;
        } else {
            assert(arg == 4 && bytes[1] == 'S' && writes < 2);
            level = bytes[3];
            if (writes++ == 0) {
                assert(level == 75);
            } else {
                const auto pending = replay_pump();
                assert(level == 56 && pending.acknowledged_valid &&
                       pending.acknowledged_percent == 75 &&
                       pending.desired_generation == replacement);
            }
        }
        return 1;
    case COFFEE_DIMMER_RX:
        assert(arg && arg <= 200);
        if (ack) {
            if (writes == 1 && !payload) {
                // A workspace edit lands while the old SET is in transit.
                const uint32_t old = replay_pump().desired_generation;
                advance_radio(g_now_us + 40000);
                assert(coffee_data_plane_pump_strength_override(56, shot, 0));
                const auto latest = replay_pump();
                replacement = latest.desired_generation;
                assert(replacement != old && latest.desired_percent == 56);
            }
            ack = false;
            return 0;
        }
        assert(payload);
        payload = false;
        return level;
    default:
        abort();
    }
}

static int32_t wait(uint8_t op, coffee_pump_turn_t *turn) {
    if (op == COFFEE_DIMMER_CLOCK_DELAY) {
        assert(turn->timeout_us && turn->timeout_us <= 100000);
        advance_radio(g_now_us + turn->timeout_us);
        return 0;
    }
    assert(op == COFFEE_DIMMER_WAIT && writes == 2);
    return -1; // Yield at the first idle wait.
}
}

extern "C" void *coffee_bus_create() { abort(); }
extern "C" void *coffee_bus_attach(void *, bool) { abort(); }
extern "C" int32_t coffee_bus_remove(void *) { abort(); }
extern "C" int32_t coffee_bus_destroy(void *) { abort(); }
extern "C" int32_t coffee_bus_reset_pins() { return 0; }
extern "C" int32_t coffee_bus_read(void *, uint8_t, uint8_t *) { abort(); }
extern "C" int32_t coffee_bus_write(void *, uint8_t, uint8_t) { abort(); }
extern "C" int32_t coffee_bus_probe(void *, uint16_t) { abort(); }
extern "C" int32_t coffee_bus_invalid_state() { return -1; }
extern "C" int32_t pump_pressure_start_conversion(void *) { abort(); }
extern "C" int32_t pump_pressure_read_conversion(void *, uint8_t *) { abort(); }
extern "C" uint64_t pump_clock() { return now_us(); }
extern "C" int32_t pump_uart(uint8_t op, const uint8_t *bytes, uint32_t argument) {
    return replay_dimmer::serial(op, bytes, argument);
}
extern "C" int32_t pump_preference(uint8_t mode) { assert(!mode); return 2; }
extern "C" void pump_power_sample(coffee_pump_power_t *out) { *out = {}; }
extern "C" int32_t pump_exchange(uint8_t op, coffee_pump_turn_t *turn) {
    return replay_dimmer::wait(op, turn);
}

static void replay_delayed_ack(const char *id) {
    replay_dimmer::shot = id;
    // The board has a UART dimmer. Any attempted I2C transaction fails
    // this trace, including an unexpected switch to the other interface.
    coffee_pump_task(nullptr);
    replay_dimmer::shot = nullptr;
    const auto done = replay_pump();
    assert(replay_dimmer::writes == 2 && done.desired_generation == replay_dimmer::replacement &&
           done.desired_percent == 56 && done.acknowledged_valid && done.acknowledged_percent == 56 &&
           done.shot_recipe_percent == 75);
}
