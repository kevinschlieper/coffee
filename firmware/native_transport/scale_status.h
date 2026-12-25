#pragma once
#include "scale_manager.h"
#include "bookoo_scale_lifecycle.h"
#include "bookoo_scale_timer.h"
#include "bookoo_scale_discovery.h"
#ifdef COFFEE_BLE_ATT_RX_DIAG
#include "bookoo_scale_att_diag.h"
#include "bookoo_scale_link_diag.h"
#endif

// Zero-initialize before use. Only the returned count of rows is valid.
typedef struct {
    coffee_scale_lifecycle_snapshot_t lifecycle;
    coffee_scale_snapshot_t sample;
    coffee_tare_view_t tare;
    coffee_bookoo_timer_status_t timer;
    uint64_t ready_at, stage_age, startup_age, sample_age;
    coffee_scale_memory_t memory;
    coffee_radio_heap_t internal, external;
    coffee_scale_notifications_t notices;
    coffee_radio_handles_t handles;
    scale_candidate_t rows[COFFEE_BLE_MAX_CANDIDATES];
    ble_addr_t peer;
    uint8_t count;
    bool selected, connected, fresh;
    uint8_t phase;
    uint32_t generation, scan, events, advertisements, timer_drops;
#ifdef COFFEE_BLE_ATT_RX_DIAG
    struct {
        coffee_scale_att_rx_diag_t receive;
        coffee_scale_link_diag_status_t link;
        coffee_scale_readback_t readback;
        coffee_scale_diag_probe_t probe;
        uint16_t mtu, descriptor;
    } diagnostics;
#endif
} coffee_scale_report_t;

uint32_t coffee_scale_report(int32_t timeout, coffee_scale_report_t *out);
