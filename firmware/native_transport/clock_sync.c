#include <stdbool.h>
#include <stdint.h>
#include <sys/time.h>

#include "esp_netif.h"
#include "esp_netif_sntp.h"
#include "esp_sntp.h"

#include "clock_sync.h"

extern void coffee_clock_synchronized(void);

/* IDF's setter is a plain global write; serialize it with lwIP's readers. */
static esp_err_t clock_sync_set_interval_on_tcpip(void *context) {
    const uint32_t interval_ms = *(const uint32_t *)context;
    esp_sntp_set_sync_interval(interval_ms);
    return ESP_OK;
}

static void clock_sync_time_changed(struct timeval *tv) {
    (void)tv;
    coffee_clock_synchronized();
}

esp_err_t coffee_sntp_open(const char *server) {
    esp_sntp_config_t config = ESP_NETIF_SNTP_DEFAULT_CONFIG(server);
    config.start = false;
    config.wait_for_sync = false;
    config.sync_cb = clock_sync_time_changed;
    return esp_netif_sntp_init(&config);
}

esp_err_t coffee_sntp_interval(uint32_t interval_ms) {
    // The TCP/IP call returns after the setter has finished using the argument.
    return esp_netif_tcpip_exec(clock_sync_set_interval_on_tcpip, &interval_ms);
}
