#ifndef COFFEE_OTA_BOOTWATCH_H
#define COFFEE_OTA_BOOTWATCH_H

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

uint64_t coffee_watch_clock(void);
bool coffee_watch_spawn(void);
void coffee_watch_delete(void);
void coffee_watch_wait(uint32_t ms);
void coffee_watch_refused(void);
void coffee_watch_expired(void);
void coffee_watch_task(void *argument);
uint8_t coffee_watch_running(bool *main);
void coffee_ota_watchdog_start(void);
void coffee_usb_ota_poc_test_hold_if_requested(void);
#ifndef ESP_PLATFORM
bool coffee_ota_watchdog_trial_active(void);
#endif

#ifdef __cplusplus
}
#endif

#endif
