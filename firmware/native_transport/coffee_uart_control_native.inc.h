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

static bool generated_commands_settled_locked(uint8_t mask) {
    return coffee_commands_settled(mask);
}

static bool control_claim_pending_begin(uint8_t mask) {
    state_lock();
    const bool ok = coffee_command_claim(mask, true);
    state_unlock();
    return ok;
}

static bool control_claim_pending_end(uint8_t mask) {
    state_lock();
    const bool ok = coffee_command_claim(mask, false);
    state_unlock();
    return ok;
}

/* Heap-free wait. The binding releases the GIL for the complete operation. */
static bool control_commands_settled(uint8_t mask) {
    for (unsigned attempt = 0; attempt < 800; attempt++) {
        state_lock();
        bool settled = generated_commands_settled_locked(mask);
        state_unlock();
        if (settled) return true;
        vTaskDelay(1);
    }
    return false;
}

bool coffee_uart_preinfusion_update(const char *shot_id,
    uint32_t generation, bool active, bool pump_enabled) {
    if (coffee_uart.control_lock == NULL ||
        xSemaphoreTake(coffee_uart.control_lock, portMAX_DELAY) != pdTRUE)
        return false;
    const coffee_control_result_t result =
        coffee_control_preinfusion_update(&COFFEE_CONTROL_CORE, shot_id,
            generation, COFFEE_BREW_OUTPUT_OWNER_ID, active, pump_enabled,
            (uint64_t)esp_timer_get_time());
    if (result == COFFEE_CONTROL_OK) control_sync_owned_mask_locked();
    xSemaphoreGive(coffee_uart.control_lock);
    return result == COFFEE_CONTROL_OK;
}

bool coffee_uart_preinfusion_stop_request(const char *shot_id,
                                          uint32_t generation) {
    if (coffee_uart.control_lock == NULL ||
        xSemaphoreTake(coffee_uart.control_lock, portMAX_DELAY) != pdTRUE)
        return false;
    const coffee_control_result_t result =
        coffee_control_preinfusion_stop_request(&COFFEE_CONTROL_CORE,
            shot_id, generation, (uint64_t)esp_timer_get_time());
    if (result == COFFEE_CONTROL_OK) control_sync_owned_mask_locked();
    xSemaphoreGive(coffee_uart.control_lock);
    return result == COFFEE_CONTROL_OK;
}
