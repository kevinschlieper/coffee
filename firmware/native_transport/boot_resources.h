#pragma once

// Kinds of opaque FreeRTOS and PSRAM reservations. Only Rust owns the startup sequence.
#define COFFEE_BOOT_CAPTURE_ITEMS 11U
#define COFFEE_BOOT_CAPTURES 12U
#define COFFEE_BOOT_EVENT_ITEMS 13U
#define COFFEE_BOOT_EVENTS 14U
#define COFFEE_BOOT_JOB_ITEMS 15U
#define COFFEE_BOOT_JOBS 16U
#define COFFEE_BOOT_LOGS 17U
#define COFFEE_BOOT_OTA 18U
#define COFFEE_BOOT_SHOTS 19U
#define COFFEE_BOOT_JSON 20U
#define COFFEE_BOOT_BREW 21U
#define COFFEE_BOOT_TELEMETRY 22U

#ifndef __XTENSA__
#ifdef __cplusplus
extern "C" {
#endif
void coffee_test_install_jobs(void *queue);
void *coffee_test_bound_jobs(void);
void coffee_test_install_logs(void *queue);
void *coffee_test_bound_logs(void);
void coffee_test_install_updates(void *queue);
void *coffee_test_bound_updates(void);
void coffee_test_install_events(void *queue);
void *coffee_test_bound_events(void);
#ifdef __cplusplus
}
#endif
#endif
