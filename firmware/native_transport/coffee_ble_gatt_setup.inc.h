int gatt_exchange_mtu(uint16_t handle, uint32_t connection_generation) {
    return ble_gattc_exchange_mtu(handle, setup_mtu_callback,
        (void *)(uintptr_t)connection_generation);
}

int gatt_discover_service(uint16_t handle, uint32_t connection_generation, uint16_t uuid) {
    // NimBLE copies the UUID into its pending discovery procedure.
    const ble_uuid16_t service = BLE_UUID16_INIT(uuid);
    return ble_gattc_disc_svc_by_uuid(handle, &service.u,
        service_discovery_callback,
        (void *)(uintptr_t)connection_generation);
}

int gatt_discover_characteristics(uint16_t handle, uint32_t connection_generation,
        uint16_t start, uint16_t end) {
    return ble_gattc_disc_all_chrs(handle, start, end,
        characteristic_discovery_callback,
        (void *)(uintptr_t)connection_generation);
}

int gatt_discover_descriptors(uint16_t handle, uint32_t connection_generation,
        uint16_t start, uint16_t end, uint32_t request_id) {
    void *callback_argument = (void *)(uintptr_t)connection_generation;
    ble_gatt_dsc_fn *callback = descriptor_discovery_callback;
#ifdef COFFEE_BLE_ATT_RX_DIAG
    if (request_id != 0) {
        callback = diagnostic_command_descriptor_callback;
        callback_argument = (void *)(uintptr_t)request_id;
    }
#else
    (void)request_id;
#endif
    return ble_gattc_disc_all_dscs(handle, start, end,
        callback, callback_argument);
}

int gatt_write_cccd(uint16_t handle, uint32_t connection_generation,
        uint16_t descriptor, uint32_t request_id, const uint8_t value[2]) {
#ifdef COFFEE_BLE_ATT_RX_DIAG
    if (request_id != 0) {
        return ble_gattc_write_flat(handle, descriptor,
            value, 2,
            diagnostic_command_write_callback,
            (void *)(uintptr_t)request_id);
    }
#else
    (void)request_id;
#endif
    return ble_gattc_write_flat(handle, descriptor,
        value, 2,
        write_complete_callback,
        (void *)(uintptr_t)connection_generation);
}
