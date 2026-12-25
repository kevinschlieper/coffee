#ifndef COFFEE_PROTOCOL_FRAME_H
#define COFFEE_PROTOCOL_FRAME_H

/* Host traffic fixtures use an independent checksum when constructing
 * packets for the production Rust codec. */
#include <stdint.h>

static inline uint8_t coffee_protocol_checksum(const uint8_t *frame,
                                               uint8_t start, uint8_t end,
                                               uint8_t mask) {
    uint32_t sum = 0;
    for (unsigned i = start; i <= end; ++i) sum += frame[i];
    return (uint8_t)(sum & mask);
}

#endif
