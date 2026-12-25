#pragma once
#include <stddef.h>
#include "brew_runtime.h"

#ifdef __cplusplus
extern "C" {
#endif
// The binding holds the GIL on entry and completes before re-entering it.
void coffee_vm_call_begin(void);
void coffee_vm_call_complete(void);
// Register a fresh native block of the requested size while holding the
// GIL. Release after boxing, including on an exception.
size_t coffee_vm_reply_bytes(void);
coffee_brew_status_t *coffee_vm_reply_register(void *block);
void coffee_vm_reply_release(coffee_brew_status_t *reply);
#ifndef ESP_PLATFORM
uint32_t coffee_test_vm_pending(void);
#endif
#ifdef __cplusplus
}
#endif
