#include "coffee_ble_publication.inc.h"

// Keep dispatch alternatives explicit for the linked stack walk.
#if defined(ESP_PLATFORM) && defined(__GNUC__) && !defined(__clang__)
#pragma GCC push_options
#pragma GCC optimize ("no-jump-tables")
#endif
int coffee_scale_startup(uint8_t command, coffee_radio_turn_t *turn) {
    switch (command) {
    case COFFEE_RADIO_BEGIN: {
        turn->config = (coffee_radio_config_t){
            .timeout = ESP_ERR_TIMEOUT, .invalid = BLE_HS_EINVAL,
            .invalid_argument = ESP_ERR_INVALID_ARG,
            .no_memory = ESP_ERR_NO_MEM, .invalid_state = ESP_ERR_INVALID_STATE,
            .already = BLE_HS_EALREADY, .done = BLE_HS_EDONE,
            .cid = BLE_L2CAP_CID_ATT, .notify_flag = BLE_GATT_CHR_F_NOTIFY,
            .write_flag = BLE_GATT_CHR_F_WRITE,
        };
        turn->now_us = (uint64_t)esp_timer_get_time();
        portENTER_CRITICAL(&owner_mux);
        manager_task_handle = xTaskGetCurrentTaskHandle();
        portEXIT_CRITICAL(&owner_mux);
        break;
    }
    case COFFEE_RADIO_INIT: return start_nimble();
    case COFFEE_RADIO_FENCE:
        turn->now_us = (uint64_t)esp_timer_get_time();
        break;
    case COFFEE_RADIO_HOST_START:
        ble_hs_cfg.sync_cb = coffee_scale_host_sync;
        ble_hs_cfg.reset_cb = coffee_scale_host_reset;
        return start_nimble_host_task();
    case COFFEE_RADIO_PARK:
        return coffee_scale_host_wait();
    default: return -1;
    }
    return 0;
}

int coffee_scale_service(uint8_t command, coffee_radio_turn_t *turn) {
    switch (command) {
    case COFFEE_RADIO_WAIT: {
        TickType_t wait = turn->wait_ms == UINT32_MAX ?
            portMAX_DELAY : pdMS_TO_TICKS(turn->wait_ms);
        if (!wait && turn->wait_ms) wait = 1;
        (void)ulTaskNotifyTake(pdTRUE, wait);
        return 0;
    }
    case COFFEE_RADIO_TIMER_WRITE:
        return ble_gattc_write_flat(turn->link.connection, turn->link.value,
            turn->payload, sizeof(turn->payload), brew_timer_write_complete_callback,
            (void *)(uintptr_t)turn->link.generation);
    case COFFEE_RADIO_WRITE_TARE:
        return ble_gattc_write_flat(turn->link.connection, turn->link.value,
            turn->payload, sizeof(turn->payload), tare_write_complete_callback,
            (void *)(uintptr_t)turn->link.generation);
    case COFFEE_RADIO_REQUEST:
        return request_queue && xQueuePeek(request_queue, &turn->request, 0) == pdTRUE;
    case COFFEE_RADIO_DEQUEUE:
        return request_queue && xQueueReceive(request_queue, &turn->request, 0) == pdTRUE;
    case COFFEE_RADIO_CALLBACK:
        return callback_queue && xQueueReceive(callback_queue, &turn->link, 0) == pdTRUE;
    case COFFEE_RADIO_ADDRESS: return ble_hs_id_infer_auto(0, &turn->address_type);
    case COFFEE_RADIO_SCAN: {
        struct ble_gap_disc_params parameters = { 0 };
        parameters.filter_duplicates = turn->filter_duplicates;
        return ble_gap_disc(turn->own_address_type, turn->duration_ms, &parameters,
            gap_event, (void *)(uintptr_t)turn->generation);
    }
    case COFFEE_RADIO_TERMINATE:
        return ble_gap_terminate(turn->link.connection, turn->terminate_reason);
    case COFFEE_RADIO_CONNECT: {
        ble_addr_t peer = { .type = turn->address_type };
        memcpy(peer.val, turn->address, sizeof(peer.val));
        return ble_gap_connect(turn->own_address_type, &peer, turn->duration_ms,
            NULL, gap_event, (void *)(uintptr_t)turn->generation);
    }
    case COFFEE_RADIO_CLOCK:
        turn->now_us = (uint64_t)esp_timer_get_time();
        break;
#ifdef COFFEE_BLE_ATT_RX_DIAG
    case COFFEE_RADIO_READBACK:
        return ble_gattc_read(turn->link.connection, turn->handles.cccd,
            cccd_readback_callback, (void *)(uintptr_t)turn->generation);
    case COFFEE_RADIO_EXCHANGE_PROBE:
        return ble_gattc_exchange_mtu(turn->link.connection, diagnostic_mtu_callback,
            (void *)(uintptr_t)turn->link.request_id);
#endif
    case COFFEE_RADIO_REARM:
        return (int)(uxQueueMessagesWaiting(callback_queue) + uxQueueMessagesWaiting(request_queue));
    case COFFEE_RADIO_REARM_CALLBACKS:
        return (int)uxQueueMessagesWaiting(callback_queue);
    default: return -1;
    }
    return 0;
}

#if defined(ESP_PLATFORM) && defined(__GNUC__) && !defined(__clang__)
#pragma GCC pop_options
#endif
