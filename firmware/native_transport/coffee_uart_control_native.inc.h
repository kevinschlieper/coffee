// Platform ports. Rust defines the fingerprint format, lock order,
// receipt semantics and the entire plan and service transaction.
#include "control_requests.h"

bool coffee_control_hash(const uint8_t prefix[9], const uint8_t *metadata,
                         size_t metadata_length, const uint8_t *payload,
                         size_t payload_length, uint8_t fingerprint[32]) {
    mbedtls_sha256_context context;
    mbedtls_sha256_init(&context);
    bool ok = mbedtls_sha256_starts(&context, 0) == 0 &&
        mbedtls_sha256_update(&context, prefix, 9) == 0;
    if (ok && metadata_length != 0) {
        ok = metadata != NULL && mbedtls_sha256_update(&context, metadata,
                                                       metadata_length) == 0;
    }
    if (ok && payload_length != 0) {
        ok = payload != NULL && mbedtls_sha256_update(&context, payload,
                                                      payload_length) == 0;
    }
    if (ok) ok = mbedtls_sha256_finish(&context, fingerprint) == 0;
    mbedtls_sha256_free(&context);
    return ok;
}

uint8_t coffee_control_lifecycle(void) {
    // Caller holds the UART state lock.
    return coffee_uart.published_lifecycle.state;
}

bool coffee_control_transmit(uint8_t port, bool acquire) {
    if (port >= COFFEE_TRANSPORT_PORTS || !coffee_uart.tx_locks[port])
        return false;
    return acquire ?
        xSemaphoreTake(coffee_uart.tx_locks[port],
                       pdMS_TO_TICKS(COFFEE_OWNER_API_TIMEOUT_MS)) == pdTRUE :
        xSemaphoreGive(coffee_uart.tx_locks[port]) == pdTRUE;
}

void coffee_control_wait_tick(void) { vTaskDelay(1); }
