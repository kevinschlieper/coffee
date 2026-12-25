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

static esp_err_t coffee_sntp_open(const char *server) {
    esp_sntp_config_t config = ESP_NETIF_SNTP_DEFAULT_CONFIG(server);
    config.start = false;
    config.wait_for_sync = false;
    config.sync_cb = clock_sync_time_changed;
    return esp_netif_sntp_init(&config);
}

enum { CLOCK_DONE, CLOCK_OPEN, CLOCK_INTERVAL, CLOCK_START, CLOCK_CLOSE };
typedef struct {
    uint8_t action;
    uint32_t interval_ms;
    const char *server;
} clock_transfer_t;

extern void coffee_clock_next(bool online, int32_t result, clock_transfer_t *transfer);

esp_err_t coffee_clock_sync_set_connected(bool online) {
    clock_transfer_t transfer = { 0 };
    esp_err_t result = ESP_OK;
    for (;;) {
        coffee_clock_next(online, result, &transfer);
        switch (transfer.action) {
        case CLOCK_DONE:
            return result;
        case CLOCK_OPEN:
            result = coffee_sntp_open(transfer.server);
            break;
        case CLOCK_INTERVAL:
            result = esp_netif_tcpip_exec(clock_sync_set_interval_on_tcpip, &transfer.interval_ms);
            break;
        case CLOCK_START:
            result = esp_netif_sntp_start();
            break;
        case CLOCK_CLOSE:
            esp_netif_sntp_deinit();
            break;
        }
    }
}
