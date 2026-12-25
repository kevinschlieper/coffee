static coffee_builtin_frame_id_t coffee_uart_protocol_frame_id(
    mp_obj_t name_object) {
    if (!mp_obj_is_str(name_object)) {
        mp_raise_TypeError(MP_ERROR_TEXT("frame name must be a string"));
    }
    size_t name_length = 0;
    const char *name = mp_obj_str_get_data(name_object, &name_length);
    coffee_builtin_frame_id_t id =
        coffee_builtin_frame_id_for_name(name, name_length);
    if (id == COFFEE_BUILTIN_FRAME_ID_COUNT) {
        mp_raise_ValueError(MP_ERROR_TEXT("unknown built-in frame"));
    }
    return id;
}

static coffee_builtin_signal_id_t coffee_uart_protocol_signal_id(
    mp_obj_t name_object) {
    if (!mp_obj_is_str(name_object)) {
        mp_raise_TypeError(MP_ERROR_TEXT("signal name must be a string"));
    }
    size_t name_length = 0;
    const char *name = mp_obj_str_get_data(name_object, &name_length);
    coffee_builtin_signal_id_t id =
        coffee_builtin_signal_id_for_name(name, name_length);
    if (id == COFFEE_BUILTIN_SIGNAL_ID_COUNT) {
        mp_raise_ValueError(MP_ERROR_TEXT("unknown built-in signal"));
    }
    return id;
}

static mp_obj_t coffee_uart_protocol_validate_frame(mp_obj_t name_object,
                                                     mp_obj_t frame_object) {
    coffee_builtin_frame_id_t id =
        coffee_uart_protocol_frame_id(name_object);
    mp_buffer_info_t frame;
    mp_get_buffer_raise(frame_object, &frame, MP_BUFFER_READ);
    return mp_obj_new_bool(coffee_builtin_frame_validate(
        id, frame.buf, frame.len));
}
static MP_DEFINE_CONST_FUN_OBJ_2(coffee_uart_protocol_validate_frame_obj,
                                 coffee_uart_protocol_validate_frame);

static mp_obj_t coffee_uart_protocol_decode_frame(mp_obj_t name_object,
                                                   mp_obj_t frame_object) {
    coffee_builtin_frame_id_t frame_id =
        coffee_uart_protocol_frame_id(name_object);
    mp_buffer_info_t frame;
    mp_get_buffer_raise(frame_object, &frame, MP_BUFFER_READ);
    int32_t values[COFFEE_BUILTIN_SIGNAL_COUNT] = {0};
    int32_t sensor_adc = -1;
    uint32_t signal_mask = 0;
    if (!coffee_builtin_frame_decode_with_sensor_adc(
            frame_id, frame.buf, frame.len, values, &signal_mask,
            &sensor_adc)) {
        mp_raise_ValueError(MP_ERROR_TEXT(
            "frame does not match the built-in protocol"));
    }
    mp_obj_t result = mp_obj_new_dict(0);
    for (unsigned i = 0; i < COFFEE_BUILTIN_SIGNAL_COUNT; ++i) {
        if ((signal_mask & ((uint32_t)1U << i)) == 0) continue;
        const coffee_builtin_signal_descriptor_t *signal =
            coffee_builtin_signal_descriptor((coffee_builtin_signal_id_t)i);
        mp_obj_t value = signal->encoding == COFFEE_BUILTIN_ENCODING_BOOLEAN ?
            mp_obj_new_bool(values[i] != 0) : mp_obj_new_int(values[i]);
        dict_store_dynamic_key(result, signal->name, value);
    }
    if (frame_id == COFFEE_BUILTIN_FRAME_GICAR_REPLY) {
        dict_store(result, MP_QSTR__sensor_adc, sensor_adc >= 0 ?
            mp_obj_new_int(sensor_adc) : mp_const_none);
    }
    return result;
}
static MP_DEFINE_CONST_FUN_OBJ_2(coffee_uart_protocol_decode_frame_obj,
                                 coffee_uart_protocol_decode_frame);

static mp_obj_t coffee_uart_protocol_decode_signal(mp_obj_t name_object,
                                                    mp_obj_t frame_object) {
    coffee_builtin_signal_id_t id =
        coffee_uart_protocol_signal_id(name_object);
    mp_buffer_info_t frame;
    mp_get_buffer_raise(frame_object, &frame, MP_BUFFER_READ);
    int32_t value = 0;
    if (!coffee_builtin_signal_decode(id, frame.buf, frame.len, &value)) {
        mp_raise_ValueError(MP_ERROR_TEXT(
            "frame does not match the signal protocol"));
    }
    const coffee_builtin_signal_descriptor_t *signal =
        coffee_builtin_signal_descriptor(id);
    return signal->encoding == COFFEE_BUILTIN_ENCODING_BOOLEAN ?
        mp_obj_new_bool(value != 0) : mp_obj_new_int(value);
}
static MP_DEFINE_CONST_FUN_OBJ_2(coffee_uart_protocol_decode_signal_obj,
                                 coffee_uart_protocol_decode_signal);

static mp_obj_t coffee_uart_protocol_encode_signal(mp_obj_t name_object,
                                                    mp_obj_t value_object) {
    coffee_builtin_signal_id_t id =
        coffee_uart_protocol_signal_id(name_object);
    const coffee_builtin_signal_descriptor_t *signal =
        coffee_builtin_signal_descriptor(id);
    int32_t value = 0;
    if (signal->encoding == COFFEE_BUILTIN_ENCODING_BOOLEAN) {
        if (value_object != mp_const_true && value_object != mp_const_false) {
            mp_raise_TypeError(MP_ERROR_TEXT("boolean signal needs bool"));
        }
        value = value_object == mp_const_true;
    } else {
        if (value_object == mp_const_true || value_object == mp_const_false) {
            mp_raise_TypeError(MP_ERROR_TEXT("numeric signal needs int"));
        }
        mp_int_t integer = mp_obj_get_int(value_object);
        if (integer < INT32_MIN || integer > INT32_MAX) {
            mp_raise_ValueError(MP_ERROR_TEXT("signal value is out of range"));
        }
        value = (int32_t)integer;
    }
    uint8_t offset = 0, mask = 0, encoded = 0;
    if (!coffee_builtin_signal_encode(id, value, &offset, &mask, &encoded)) {
        mp_raise_ValueError(MP_ERROR_TEXT("signal value is out of range"));
    }
    mp_obj_t items[3] = {mp_obj_new_int(offset), mp_obj_new_int(mask),
                         mp_obj_new_int(encoded)};
    return mp_obj_new_tuple(3, items);
}
static MP_DEFINE_CONST_FUN_OBJ_2(coffee_uart_protocol_encode_signal_obj,
                                 coffee_uart_protocol_encode_signal);

static mp_obj_t coffee_uart_protocol_repair_frame(mp_obj_t name_object,
                                                   mp_obj_t frame_object) {
    coffee_builtin_frame_id_t id =
        coffee_uart_protocol_frame_id(name_object);
    mp_buffer_info_t frame;
    mp_get_buffer_raise(frame_object, &frame, MP_BUFFER_READ);
    uint8_t result[COFFEE_BUILTIN_MAX_FRAME_BYTES] = {0};
    const coffee_builtin_frame_descriptor_t *descriptor =
        coffee_builtin_frame_descriptor(id);
    if (frame.len != descriptor->length || frame.len > sizeof(result)) {
        mp_raise_ValueError(MP_ERROR_TEXT("frame length does not match"));
    }
    memcpy(result, frame.buf, frame.len);
    if (!coffee_builtin_frame_repair(id, result, frame.len)) {
        mp_raise_ValueError(MP_ERROR_TEXT("frame checksum repair failed"));
    }
    return mp_obj_new_bytes(result, frame.len);
}
static MP_DEFINE_CONST_FUN_OBJ_2(coffee_uart_protocol_repair_frame_obj,
                                 coffee_uart_protocol_repair_frame);

static mp_obj_t coffee_uart_protocol_make_frame(mp_obj_t name_object,
                                                 mp_obj_t payload_object) {
    coffee_builtin_frame_id_t id =
        coffee_uart_protocol_frame_id(name_object);
    mp_buffer_info_t payload;
    mp_get_buffer_raise(payload_object, &payload, MP_BUFFER_READ);
    uint8_t frame[COFFEE_BUILTIN_MAX_FRAME_BYTES] = {0};
    if (!coffee_builtin_frame_make(id, payload.buf, payload.len, frame)) {
        mp_raise_ValueError(MP_ERROR_TEXT(
            "payload does not match the built-in frame"));
    }
    const coffee_builtin_frame_descriptor_t *descriptor =
        coffee_builtin_frame_descriptor(id);
    return mp_obj_new_bytes(frame, descriptor->length);
}
static MP_DEFINE_CONST_FUN_OBJ_2(coffee_uart_protocol_make_frame_obj,
                                 coffee_uart_protocol_make_frame);
