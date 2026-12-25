#ifdef COFFEE_BLE_ATT_RX_DIAG
/* Called by the opt-in NimBLE source patches on the host task.  Counters stay
 * cumulative for this boot so a disconnect cannot erase receive evidence. */
void coffee_ble_diag_att_dispatch(uint16_t conn_handle, uint8_t opcode) {
    portENTER_CRITICAL(&owner_mux);
    coffee_scale_att_rx_diag_dispatch(conn_handle, opcode);
    portEXIT_CRITICAL(&owner_mux);
}

void coffee_ble_diag_att_notify_pullup_failed(uint16_t conn_handle,
                                               int result) {
    portENTER_CRITICAL(&owner_mux);
    coffee_scale_att_rx_diag_notify_pullup_failure(conn_handle, result);
    portEXIT_CRITICAL(&owner_mux);
}

/* Called after the notify request base has been pulled up and before security
 * and GAP filtering. */
void coffee_ble_diag_att_notify_rx(uint16_t conn_handle,
                                   uint16_t attr_handle) {
    portENTER_CRITICAL(&owner_mux);
    coffee_scale_ingress_locked(conn_handle, attr_handle);
    portEXIT_CRITICAL(&owner_mux);
}

void coffee_ble_diag_att_trace_connection_birth(uint16_t conn_handle,
                                                uint32_t generation) {
    coffee_scale_birth(conn_handle, generation);
}

uint64_t coffee_ble_diag_att_trace_rx(uint16_t conn_handle, uint16_t cid,
                                      const struct os_mbuf *mbuf) {
    return coffee_trace_packet(COFFEE_SCALE_ATT_TRACE_RX, conn_handle, cid,
        mbuf, mbuf ? OS_MBUF_PKTLEN(mbuf) : 0);
}

uint64_t coffee_ble_diag_att_trace_rx_fault(uint16_t conn_handle,
                                            uint16_t cid, int result) {
    return coffee_trace_fault(conn_handle, cid, result);
}

uint64_t coffee_ble_diag_att_trace_tx(uint16_t conn_handle, uint16_t cid,
                                      const struct os_mbuf *mbuf) {
    return coffee_trace_packet(COFFEE_SCALE_ATT_TRACE_TX, conn_handle, cid,
        mbuf, mbuf ? OS_MBUF_PKTLEN(mbuf) : 0);
}

void coffee_ble_diag_att_trace_complete(uint64_t cookie, int result) {
    coffee_trace_finish(cookie, result);
}

int32_t coffee_trace_terminate(uint16_t handle, uint8_t reason) {
    return ble_gap_terminate(handle, reason);
}

int coffee_ble_diag_gattc_terminate(uint16_t conn_handle, uint16_t cid,
                                    uint8_t opcode, int timeout_status,
                                    uint8_t requested_reason) {
    return coffee_trace_timeout(conn_handle, cid, opcode, timeout_status, requested_reason);
}
#endif

static void hold_unavailable_until_reboot(void) {
    for (;;) (void)ulTaskNotifyTake(pdTRUE, portMAX_DELAY);
}

static void wake_manager(void) {
    TaskHandle_t task;
    portENTER_CRITICAL(&owner_mux);
    task = manager_task_handle;
    portEXIT_CRITICAL(&owner_mux);
    if (task != NULL) xTaskNotifyGive(task);
}
