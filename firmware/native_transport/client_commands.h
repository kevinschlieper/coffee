#pragma once
#include "transport_core.h"
#include "coffee_profile_metrics.h"
#include <stdbool.h>
#include <stdint.h>

// Workspace attachment results shared with the binding.
#define COFFEE_CLIENT_ATTACHED 0U
#define COFFEE_CLIENT_BOOT_FAILED 1U
#define COFFEE_CLIENT_PROFILE_MISMATCH 2U
#define COFFEE_CLIENT_START_FAILED 3U
#define COFFEE_CLIENT_ATTACHED_BREW_CREATE_FAILED 4U
typedef uint8_t machine_attach_result_t;
enum {
    MACHINE_ATTACHED = COFFEE_CLIENT_ATTACHED,
    MACHINE_ATTACHED_BREW_CREATE_FAILED = COFFEE_CLIENT_ATTACHED_BREW_CREATE_FAILED,
    MACHINE_BOOT_FAILED = COFFEE_CLIENT_BOOT_FAILED,
    MACHINE_PROFILE_MISMATCH = COFFEE_CLIENT_PROFILE_MISMATCH,
    MACHINE_START_FAILED = COFFEE_CLIENT_START_FAILED,
};

// IDs are initialized fixed arrays, including their terminating NUL.
// Attach and detach acquire their own locks. The port stops admitting
// binding calls before detaching the one workspace.
machine_attach_result_t coffee_machine_attach(const char id[65], const char expected[65]);
bool coffee_machine_detach(void);

// A live query requests only the lifecycle and availability. All
// supplied outputs come from one short Rust-owned UART state lock.
bool coffee_client_snapshot(coffee_lifecycle_t *lifecycle,
                            coffee_uart_traffic_t *traffic,
                            uint8_t pending[2], char id[65]);
#ifndef ESP_PLATFORM
bool coffee_uart_commit_run(void);
#endif
bool coffee_client_retry(const char id[65], const char expected[65]);
void coffee_uart_request_stop(void);
bool coffee_session_id_valid(const char session[64]);
#ifndef ESP_PLATFORM
bool coffee_client_may_open(const char session[64], const char profile[65],
                            const char id[65], const char expected[65]);
void coffee_client_opened(const char session[64]);
bool coffee_client_running(void);
#endif
