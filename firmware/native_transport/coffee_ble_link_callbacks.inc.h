#ifdef COFFEE_BLE_ATT_RX_DIAG
bool coffee_scale_actual(uint16_t handle, coffee_scale_link_diag_actual_t *actual) {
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

static const coffee_scale_link_diag_params_t *gap_parameters(
        coffee_scale_link_diag_params_t *out, const struct ble_gap_upd_params *in) {
    if (!in) return NULL;
    *out = (coffee_scale_link_diag_params_t){ in->itvl_min, in->itvl_max,
                                              in->latency, in->supervision_timeout };
    return out;
}
#endif
