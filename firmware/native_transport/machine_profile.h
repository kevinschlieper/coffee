#pragma once
#include <stdlib.h>
#include "transport_core.h"

#ifdef __cplusplus
extern "C" {
#endif

// Pre-VM flash operations. Rust requests the read and copies only an admitted profile.
uint8_t *coffee_profile_read(size_t *length, uint8_t digest[32]);
bool coffee_profile_requested(void);
bool coffee_machine_profile_load(const uint8_t *bytes, size_t size, const uint8_t digest[32]);
void coffee_uart_boot(void);

static inline __attribute__((always_inline)) void coffee_profile_acquire(void) {
    if (coffee_profile_requested()) {
        size_t length = 0;
        uint8_t digest[32] = {0};
        uint8_t *bytes = coffee_profile_read(&length, digest);
        coffee_machine_profile_load(bytes, length, digest);
        free(bytes);
    }
}

void coffee_uart_profile_revision(char out[65]);
bool coffee_uart_port_config(unsigned index, coffee_uart_config_t *out);

#ifndef ESP_PLATFORM
bool coffee_machine_profile_decode(const uint8_t *bytes, size_t size, coffee_uart_config_t ports[2]);
#endif
#ifdef __cplusplus
}
#endif
