static void state_lock(void) {
    portENTER_CRITICAL(&coffee_uart.state_mux);
}

static void state_unlock(void) {
    portEXIT_CRITICAL(&coffee_uart.state_mux);
}

static void capture_lock(void) {
    portENTER_CRITICAL(&coffee_uart.capture_mux);
}

static void capture_unlock(void) {
    portEXIT_CRITICAL(&coffee_uart.capture_mux);
}

void coffee_uart_set_bits(void *events, uint32_t bits) {
    xEventGroupSetBits((EventGroupHandle_t)events, bits);
}

void coffee_uart_clear_bits(void *events, uint32_t bits) {
    xEventGroupClearBits((EventGroupHandle_t)events, bits);
}

uint32_t coffee_uart_wait_bits(void *events, uint32_t bits, bool clear) {
    return xEventGroupWaitBits((EventGroupHandle_t)events, bits,
        clear ? pdTRUE : pdFALSE, pdFALSE, portMAX_DELAY);
}

#include "coffee_uart_port.inc.h"

#include "coffee_uart_lease.inc.h"

static int idf_drain_tx(void *context, unsigned port, uint32_t timeout_ms) {
    (void)context;
    if (port >= COFFEE_TRANSPORT_PORTS ||
        coffee_uart.tx_locks[port] == NULL) {
        return ESP_ERR_INVALID_ARG;
    }
    TickType_t started = xTaskGetTickCount();
    TickType_t budget = pdMS_TO_TICKS(timeout_ms);
    if (xSemaphoreTake(coffee_uart.tx_locks[port], budget) != pdTRUE) {
        return ESP_ERR_TIMEOUT;
    }
    TickType_t elapsed = xTaskGetTickCount() - started;
    TickType_t remaining = elapsed < budget ? budget - elapsed : 0;
    esp_err_t result = uart_wait_tx_done((uart_port_t)port, remaining);
    xSemaphoreGive(coffee_uart.tx_locks[port]);
    return result;
}
