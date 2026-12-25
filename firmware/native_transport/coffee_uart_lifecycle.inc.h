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

uint32_t coffee_uart_tick_count(void) {
    return xTaskGetTickCount();
}

bool coffee_uart_wait_tx(unsigned port, uint32_t ticks) {
    return uart_wait_tx_done((uart_port_t)port, ticks) == ESP_OK;
}
