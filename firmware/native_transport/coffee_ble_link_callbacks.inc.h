static uint16_t uuid16_value(const ble_uuid_any_t *uuid) {
    if (uuid == NULL || uuid->u.type != BLE_UUID_TYPE_16) return 0;
    return uuid->u16.value;
}

#ifdef COFFEE_BLE_ATT_RX_DIAG
bool coffee_scale_actual(coffee_scale_link_diag_event_t *event) {
    uint16_t handle = event->connection_handle;
    coffee_scale_link_diag_actual_t *actual = &event->data.actual;
    struct ble_gap_conn_desc desc = { 0 };
    /* Called from the GAP callback without owner_mux; the pinned NimBLE API
     * takes its own host lock while reading the live descriptor. */
    if (ble_gap_conn_find(handle, &desc) != 0) return false;
    actual->interval = desc.conn_itvl;
    actual->latency = desc.conn_latency;
    actual->supervision_timeout = desc.supervision_timeout;
    actual->role = desc.role;
    actual->security_flags =
        (desc.sec_state.encrypted ? COFFEE_SCALE_LINK_DIAG_SECURITY_ENCRYPTED : 0) |
        (desc.sec_state.authenticated ? COFFEE_SCALE_LINK_DIAG_SECURITY_AUTHENTICATED : 0) |
        (desc.sec_state.bonded ? COFFEE_SCALE_LINK_DIAG_SECURITY_BONDED : 0) |
        (desc.sec_state.authorize ? COFFEE_SCALE_LINK_DIAG_SECURITY_AUTHORIZED : 0);
    actual->security_key_size = desc.sec_state.key_size;
    return true;
}

static void link_diag_copy_params(coffee_scale_link_diag_params_t *target,
                                  const struct ble_gap_upd_params *source) {
    if (target == NULL || source == NULL) return;
    target->interval_min = source->itvl_min;
    target->interval_max = source->itvl_max;
    target->latency = source->latency;
    target->supervision_timeout = source->supervision_timeout;
}

static void link_diag_record_update_request(uint8_t kind, uint16_t handle,
        uint32_t generation, uint64_t time_us,
        const struct ble_gap_upd_params *peer,
        const struct ble_gap_upd_params *self) {
    coffee_scale_link_diag_event_t event = { 0 };
    event.time_us = time_us;
    event.generation = generation;
    event.connection_handle = handle;
    event.kind = kind;
    if (peer != NULL) {
        link_diag_copy_params(&event.data.update_request.peer, peer);
        event.flags |= COFFEE_SCALE_LINK_DIAG_PEER_PARAMS_VALID;
    }
    if (self != NULL) {
        link_diag_copy_params(&event.data.update_request.self, self);
        event.flags |= COFFEE_SCALE_LINK_DIAG_SELF_PARAMS_VALID;
    }
    coffee_scale_link_event(&event);
}

static void link_diag_record_actual_event(uint8_t kind, uint16_t handle,
        uint32_t generation, int32_t status, uint64_t time_us) {
    coffee_scale_link_diag_event_t event = { 0 };
    event.time_us = time_us;
    event.generation = generation;
    event.connection_handle = handle;
    event.kind = kind;
    event.status = status;
    coffee_scale_link_event(&event);
}
#endif

static void sync_callback(void) {
    callback_event_t event = { .kind = EVENT_SYNC };
    coffee_scale_queue_callback(&event);
}

static void reset_callback(int reason) {
    callback_event_t event = {
        .kind = EVENT_HOST_RESET,
        .status = reason,
        .received_us = (uint64_t)esp_timer_get_time(),
    };
    coffee_scale_queue_callback(&event);
}
