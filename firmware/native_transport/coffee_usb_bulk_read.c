#include "coffee_usb_bulk_read.h"

extern uint8_t coffee_usb_drain_read(coffee_usb_drain_t *storage, uint32_t count,
                                     uint64_t now, coffee_usb_bulk_read_stats_t *stats,
                                     uint32_t *received);

uint8_t coffee_usb_drain_available(coffee_usb_drain_t *drain, uint8_t *destination,
                                   uint32_t length, uint32_t *received,
                                   coffee_usb_bulk_read_stats_t *stats) {
    if (!destination || *received >= length) return COFFEE_DRAIN_DONE;
    for (;;) {
        const uint32_t count = coffee_usb_ring(destination + *received, length - *received);
        const uint8_t action = coffee_usb_drain_read(drain, count,
            count ? 0 : coffee_usb_clock_ms(), stats, received);
        if (action != COFFEE_DRAIN_MORE) return action;
    }
}

size_t coffee_usb_bulk_read(uint8_t *destination, uint32_t length,
                            uint32_t timeout_ms, coffee_usb_bulk_read_stats_t *stats) {
    if (!destination || !length) return 0;
    coffee_usb_drain_t drain;
    coffee_usb_drain_start(&drain, coffee_usb_clock_ms(), length, timeout_ms, true);
    uint32_t received = 0;
    for (;;) {
        switch (coffee_usb_drain_available(&drain, destination, length, &received, stats)) {
            case COFFEE_DRAIN_POLL: coffee_usb_poll(); break;
            case COFFEE_DRAIN_PAUSE: coffee_usb_pause(); break;
            default: return received;
        }
    }
}
