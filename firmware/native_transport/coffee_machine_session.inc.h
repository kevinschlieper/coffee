// The owner handle stays installed across VM restarts.
void coffee_workspace_wake_retry(void *task) { xTaskNotifyGive((TaskHandle_t)task); }

const char *coffee_workspace_firmware(void) { return COFFEE_FIRMWARE_REVISION; }
const char *coffee_workspace_transport(void) { return COFFEE_TRANSPORT_REVISION; }
