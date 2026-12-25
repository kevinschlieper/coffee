static mp_obj_t coffee_ble_configure(mp_obj_t address_obj,
                                     mp_obj_t address_type_obj) {
    size_t length;
    const char *address_text = mp_obj_str_get_data(address_obj, &length);
    mp_int_t address_type = mp_obj_get_int(address_type_obj);
    if (address_type < 0 || address_type > 1) {
        mp_raise_ValueError(MP_ERROR_TEXT("BLE address type must be 0 or 1"));
    }
    uint8_t text[17];
    if (length != sizeof(text)) {
        mp_raise_ValueError(MP_ERROR_TEXT("BLE address must use six colon-separated octets"));
    }
    memcpy(text, address_text, sizeof(text));
    const uint8_t result = coffee_scale_configure((uint8_t)address_type, text);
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

static mp_obj_t coffee_ble_scan(void) {
    const uint8_t result = coffee_scale_scan();
    if (result == SCALE_FULL) {
        mp_raise_msg(&mp_type_RuntimeError, MP_ERROR_TEXT("scale request queue is full"));
    }
    if (result != SCALE_QUEUED) {
        mp_raise_msg(&mp_type_RuntimeError,
            MP_ERROR_TEXT("scale scan is unavailable in the current state"));
    }
    return mp_const_true;
}
static MP_DEFINE_CONST_FUN_OBJ_0(coffee_ble_scan_obj, coffee_ble_scan);

static mp_obj_t coffee_ble_select(mp_obj_t candidate_id_obj,
                                  mp_obj_t generation_obj) {
    mp_int_t candidate_id = mp_obj_get_int(candidate_id_obj);
    mp_int_t generation = mp_obj_get_int(generation_obj);
    if (candidate_id < 0 || candidate_id >= COFFEE_BLE_MAX_CANDIDATES ||
        generation < 0) {
        mp_raise_ValueError(MP_ERROR_TEXT("candidate id or scan generation is invalid"));
    }
    scale_candidate_t selected;
    const uint8_t result = coffee_scale_select((uint8_t)candidate_id, (uint32_t)generation, &selected);
    if (result == SCALE_FULL) {
        mp_raise_msg(&mp_type_RuntimeError, MP_ERROR_TEXT("scale request queue is full"));
    }
    if (result != SCALE_QUEUED) {
        mp_raise_msg(&mp_type_RuntimeError,
            MP_ERROR_TEXT("candidate is stale or not selectable"));
    }
    return candidate_object(&selected, (uint8_t)candidate_id, (uint32_t)generation);
}
static MP_DEFINE_CONST_FUN_OBJ_2(coffee_ble_select_obj, coffee_ble_select);

#ifdef COFFEE_BLE_ATT_RX_DIAG
static mp_obj_t coffee_ble_probe(mp_obj_t kind_obj) {
    size_t name_length = 0;
    const char *name = mp_obj_str_get_data(kind_obj, &name_length);
    coffee_scale_diag_probe_kind_t kind;
    if (name_length == 3 && memcmp(name, "mtu", 3) == 0) {
        kind = COFFEE_SCALE_DIAG_PROBE_MTU;
    } else if (name_length == 21 &&
        memcmp(name, "command_notifications", 21) == 0) {
        kind = COFFEE_SCALE_DIAG_PROBE_COMMAND_NOTIFICATIONS;
    } else {
        mp_raise_ValueError(MP_ERROR_TEXT(
            "probe must be 'mtu' or 'command_notifications'"));
    }

    uint32_t ticket = 0;
    uint8_t result = coffee_scale_probe((uint8_t)kind, &ticket);
    if (result == SCALE_BUSY) {
        mp_raise_msg(&mp_type_RuntimeError,
            MP_ERROR_TEXT("a diagnostic probe is already pending"));
    }
    if (result == SCALE_FULL) {
        mp_raise_msg(&mp_type_RuntimeError,
            MP_ERROR_TEXT("scale request queue is full"));
    }
    if (result != SCALE_QUEUED) {
        mp_raise_msg(&mp_type_RuntimeError,
            MP_ERROR_TEXT("diagnostic probe requires a ready connection"));
    }
    return mp_obj_new_int_from_uint(ticket);
}
static MP_DEFINE_CONST_FUN_OBJ_1(coffee_ble_probe_obj, coffee_ble_probe);
#endif

static mp_obj_t coffee_ble_tare_with_ack(mp_obj_t acknowledge_obj) {
    mp_int_t acknowledge = mp_obj_get_int(acknowledge_obj);
    if (acknowledge < 0) {
        mp_raise_ValueError(MP_ERROR_TEXT("tare acknowledgement id must be nonnegative"));
    }
    uint32_t ticket = 0;
    uint8_t result = coffee_scale_tare((uint32_t)acknowledge, &ticket);
    if (result == TARE_OFFLINE)
        mp_raise_msg(&mp_type_RuntimeError, MP_ERROR_TEXT("scale is not ready for tare"));
    if (result == TARE_PROBING)
        mp_raise_msg(&mp_type_RuntimeError,
            MP_ERROR_TEXT("diagnostic GATT operation is still pending"));
    if (result == TARE_PENDING)
        mp_raise_msg(&mp_type_RuntimeError, MP_ERROR_TEXT("previous tare is still pending"));
    if (result == TARE_NO_PRIOR)
        mp_raise_ValueError(MP_ERROR_TEXT("there is no prior tare to acknowledge"));
    if (result == TARE_FULL)
        mp_raise_msg(&mp_type_RuntimeError, MP_ERROR_TEXT("scale request queue is full"));
    if (result != TARE_ACCEPTED)
        mp_raise_msg(&mp_type_RuntimeError,
            MP_ERROR_TEXT("read the previous tare disposition before requesting another"));
    return mp_obj_new_int_from_uint(ticket);
}
