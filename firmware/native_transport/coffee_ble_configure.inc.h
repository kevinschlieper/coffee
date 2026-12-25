static mp_obj_t coffee_ble_configure(mp_obj_t address_obj,
                                     mp_obj_t address_type_obj) {
    // Numeric conversion can run Python. Borrow the exact string only
    // after it returns. Rust parses a copy of the peer before publication.
    mp_int_t address_type = mp_obj_get_int(address_type_obj);
    if (address_type < 0 || address_type > 1) {
        mp_raise_ValueError(MP_ERROR_TEXT("BLE address type must be 0 or 1"));
    }
    size_t length;
    const char *text = mp_obj_str_get_data(address_obj, &length);
    if (length != 17) {
        mp_raise_ValueError(MP_ERROR_TEXT("BLE address must use six colon-separated octets"));
    }
    const uint8_t result = coffee_scale_configure((uint8_t)address_type, (const uint8_t *)text);
    if (result == SCALE_INVALID) {
        mp_raise_ValueError(MP_ERROR_TEXT("BLE address must use six colon-separated octets"));
    }
    if (result != SCALE_QUEUED) {
        mp_raise_msg(&mp_type_RuntimeError,
            MP_ERROR_TEXT("BLE owner already started with another selection"));
    }
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_2(coffee_ble_configure_obj, coffee_ble_configure);
