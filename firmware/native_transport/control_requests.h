// Typed synchronous operations on the Rust control owner.
#pragma once
#include "control_core.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef enum {
    COFFEE_UART_CONTROL_NATIVE_OK = 0,
    COFFEE_UART_CONTROL_NATIVE_INVALID_SESSION_ID,
    COFFEE_UART_CONTROL_NATIVE_NOT_RUNNING,
    COFFEE_UART_CONTROL_NATIVE_IDENTITY,
    COFFEE_UART_CONTROL_NATIVE_OPEN_REJECTED,
    COFFEE_UART_CONTROL_NATIVE_BUSY,
    COFFEE_UART_CONTROL_NATIVE_STALE_SESSION,
    COFFEE_UART_CONTROL_NATIVE_DIGEST,
    COFFEE_UART_CONTROL_NATIVE_REQUEST,
    COFFEE_UART_CONTROL_NATIVE_TX_LOCK,
    COFFEE_UART_CONTROL_NATIVE_UNSETTLED,
    COFFEE_UART_CONTROL_NATIVE_BARRIER,
    COFFEE_UART_CONTROL_NATIVE_BARRIER_LOST,
    COFFEE_UART_CONTROL_NATIVE_POLL_REJECTED,
} coffee_uart_control_native_error_t;

typedef struct {
    const char *session_id;
    const char *runtime_id;
    const char *profile_revision;
    uint32_t lease_ms;
    bool service_session;
} coffee_uart_control_open_input_t;

typedef struct {
    uint32_t run_generation;
} coffee_uart_control_open_result_t;

coffee_uart_control_native_error_t coffee_uart_control_open_native(
    const coffee_uart_control_open_input_t *input,
    coffee_uart_control_open_result_t *result);
// Preparation borrows the payload under the GIL. Only on success may
// the binding pass the detached output and digest to a waiting owner.
coffee_uart_control_native_error_t coffee_uart_control_prepare_plan(
    uint32_t expected_generation, const uint8_t *payload, size_t length,
    coffee_control_plan_t *plan, uint8_t fingerprint[32]);
coffee_uart_control_native_error_t coffee_uart_control_prepare_service(
    const uint8_t *payload, size_t length,
    coffee_control_service_request_t *request, uint8_t fingerprint[32]);
coffee_uart_control_native_error_t coffee_uart_control_publish_native(
    const char *session_id, uint32_t expected_generation, uint32_t request_id,
    const coffee_control_plan_t *plan, const uint8_t fingerprint[32],
    coffee_control_request_receipt_t *receipt_snapshot);
coffee_uart_control_native_error_t coffee_uart_control_service_native(
    const char *session_id, uint32_t request_id,
    const coffee_control_service_request_t *request,
    const uint8_t fingerprint[32],
    coffee_control_request_receipt_t *receipt_snapshot);
coffee_uart_control_native_error_t coffee_uart_control_inject_native(
    const char *session_id, coffee_direction_t direction,
    const uint8_t *frame, size_t frame_length, uint32_t request_id,
    uint32_t deadline_ms, coffee_control_request_receipt_t *receipt_snapshot);
coffee_uart_control_native_error_t coffee_uart_control_renew_native(
    const char *session_id, uint32_t request_id, uint32_t lease_ms,
    coffee_control_request_receipt_t *receipt_snapshot);
coffee_uart_control_native_error_t coffee_uart_control_close_native(
    const char *session_id, uint32_t request_id,
    coffee_control_request_receipt_t *receipt_snapshot);
coffee_uart_control_native_error_t coffee_uart_control_status_native(
    const char *session_id, coffee_uart_control_status_t *status);
coffee_uart_control_native_error_t coffee_uart_control_receipt_native(
    const char *session_id, uint32_t request_id,
    coffee_control_request_receipt_t *snapshot);
coffee_uart_control_native_error_t coffee_uart_control_poll_native(
    const char *session_id, uint8_t limit, coffee_control_poll_t *poll);
#ifndef ESP_PLATFORM
bool coffee_uart_control_auto_stop_cancel(uint32_t owner_id);
#endif

#ifdef __cplusplus
}
#endif
