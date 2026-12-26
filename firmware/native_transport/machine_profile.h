#pragma once
#include "transport_core.h"

#ifdef __cplusplus
extern "C" {
#endif

// Only the pre-VM owner can mount the read-only LittleFS instance.
uint8_t *coffee_profile_read(size_t capacity, size_t *length, uint8_t digest[32]);
void coffee_profile_release(uint8_t *bytes);

void coffee_uart_profile_revision(char out[65]);
bool coffee_uart_port_config(unsigned index, coffee_uart_config_t *out);

#ifndef ESP_PLATFORM
bool coffee_profile_acquire(void);
bool coffee_machine_profile_decode(const uint8_t *bytes, size_t size, coffee_uart_config_t ports[2]);
#endif
#ifdef __cplusplus
}
#endif
