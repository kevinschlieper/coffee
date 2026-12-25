void *coffee_trace_allocate(size_t count, size_t size) {
    return heap_caps_calloc(count, size, MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
}

void coffee_trace_release(void *records) {
    heap_caps_free(records);
}

static mp_obj_t att_trace_snapshot_object(
        const coffee_scale_att_trace_snapshot_t *snapshot,
        bool storage_available, bool storage_failed) {
    mp_obj_t result = mp_obj_new_dict(0);
    const char *state = coffee_scale_att_trace_state_name(snapshot->state);
    put(result, MP_QSTR_state, mp_obj_new_str(state, strlen(state)));
    put(result, MP_QSTR_storage_available,
        mp_obj_new_bool(storage_available));
    put(result, MP_QSTR_storage_failed, mp_obj_new_bool(storage_failed));
    put(result, MP_QSTR_capture_id,
        mp_obj_new_int_from_uint(snapshot->capture_id));
    put(result, MP_QSTR_armed_at_us,
        mp_obj_new_int_from_ull(snapshot->armed_at_us));
    put(result, MP_QSTR_deadline_us,
        mp_obj_new_int_from_ull(snapshot->arm_deadline_us));
    put(result, MP_QSTR_connection_birth_at_us,
        mp_obj_new_int_from_ull(snapshot->connection_birth_at_us));
    put(result, MP_QSTR_connection_birth_seen,
        mp_obj_new_bool(snapshot->connection_birth_seen));
    put(result, MP_QSTR_connected_at_us,
        mp_obj_new_int_from_ull(snapshot->connected_at_us));
    put(result, MP_QSTR_stopped_at_us,
        mp_obj_new_int_from_ull(snapshot->stopped_at_us));
    put(result, MP_QSTR_connection_handle,
        mp_obj_new_int(snapshot->connection_handle));
    put(result, MP_QSTR_connection_generation,
        mp_obj_new_int_from_uint(snapshot->connection_generation));
    put(result, MP_QSTR_disconnect_status,
        mp_obj_new_int(snapshot->disconnect_status));
    put(result, MP_QSTR_capacity, mp_obj_new_int(snapshot->capacity));
    put(result, MP_QSTR_record_count,
        mp_obj_new_int_from_uint(snapshot->record_count));
    put(result, MP_QSTR_dropped_packets,
        mp_obj_new_int_from_uint(snapshot->dropped_packets));
    put(result, MP_QSTR_truncated_packets,
        mp_obj_new_int_from_uint(snapshot->truncated_packets));
    put(result, MP_QSTR_copy_failures,
        mp_obj_new_int_from_uint(snapshot->copy_failures));
    put(result, MP_QSTR_stale_completions,
        mp_obj_new_int_from_uint(snapshot->stale_completions));
    put(result, MP_QSTR_gattc_timeout_seen,
        mp_obj_new_bool(snapshot->gattc_timeout_seen));
    if (snapshot->gattc_timeout_seen) {
        mp_obj_t timeout = mp_obj_new_dict(0);
        put(timeout, MP_QSTR_time_us,
            mp_obj_new_int_from_ull(snapshot->gattc_timeout_at_us));
        put(timeout, MP_QSTR_opcode,
            mp_obj_new_int(snapshot->gattc_timeout_opcode));
        put(timeout, MP_QSTR_connection_handle,
            mp_obj_new_int(snapshot->gattc_timeout_handle));
        put(timeout, MP_QSTR_connection_generation,
            mp_obj_new_int_from_uint(snapshot->gattc_timeout_generation));
        put(timeout, MP_QSTR_cid, mp_obj_new_int(snapshot->gattc_timeout_cid));
        put(timeout, MP_QSTR_status,
            mp_obj_new_int(snapshot->gattc_timeout_status));
        put(timeout, MP_QSTR_requested_reason,
            mp_obj_new_int(snapshot->gattc_timeout_reason));
        put(timeout, MP_QSTR_terminate_result,
            mp_obj_new_int(snapshot->terminate_result));
        put(result, MP_QSTR_gattc_timeout, timeout);
    } else {
        put(result, MP_QSTR_gattc_timeout, mp_const_none);
    }
    return result;
}

static mp_obj_t coffee_ble_att_trace_status(void) {
    coffee_scale_att_trace_snapshot_t snapshot;
    bool failed = coffee_trace_status(&snapshot);
    return att_trace_snapshot_object(&snapshot, snapshot.capacity != 0, failed);
}
static MP_DEFINE_CONST_FUN_OBJ_0(coffee_ble_att_trace_status_obj,
                                 coffee_ble_att_trace_status);

static mp_obj_t coffee_ble_att_trace_arm(mp_obj_t duration_obj) {
    mp_int_t duration_seconds = mp_obj_get_int(duration_obj);
    if (duration_seconds < 1 || duration_seconds > 45) {
        mp_raise_ValueError(MP_ERROR_TEXT(
            "ATT trace duration must be 1 to 45 seconds"));
    }

    coffee_trace_receipt_t reply;
    coffee_trace_arm((uint32_t)duration_seconds, &reply);
    const bool armed = reply.id != 0;
    const char *state = coffee_scale_att_trace_state_name(reply.state);
    const char *reason = reply.available ?
        (armed ? "" : "capture_active_or_unavailable") : "psram_unavailable";
    mp_obj_t result = mp_obj_new_dict(0);
    put(result, MP_QSTR_armed, mp_obj_new_bool(armed));
    put(result, MP_QSTR_capture_id, armed ?
        mp_obj_new_int_from_uint(reply.id) : mp_const_none);
    put(result, MP_QSTR_state, mp_obj_new_str(state, strlen(state)));
    put(result, MP_QSTR_storage_failed, mp_obj_new_bool(reply.failed));
    if (!armed) put(result, MP_QSTR_reason,
                    mp_obj_new_str(reason, strlen(reason)));
    return result;
}
static MP_DEFINE_CONST_FUN_OBJ_1(coffee_ble_att_trace_arm_obj,
                                 coffee_ble_att_trace_arm);

static mp_obj_t coffee_ble_att_trace_stop(void) {
    coffee_trace_receipt_t reply;
    coffee_trace_stop(&reply);
    const char *state = coffee_scale_att_trace_state_name(reply.state);
    mp_obj_t result = mp_obj_new_dict(0);
    put(result, MP_QSTR_stopped, mp_obj_new_bool(reply.stopped));
    put(result, MP_QSTR_state, mp_obj_new_str(state, strlen(state)));
    return result;
}
static MP_DEFINE_CONST_FUN_OBJ_0(coffee_ble_att_trace_stop_obj,
                                 coffee_ble_att_trace_stop);

typedef struct {
    coffee_scale_att_trace_record_t record;
    coffee_scale_att_trace_page_t page;
} coffee_ble_att_trace_page_data_t;

static void att_trace_append_pdu_hex(
        vstr_t *hex,
        const coffee_scale_att_trace_record_t *record) {
    static const char hex_digits[] = "0123456789abcdef";
    char *output = vstr_add_len(hex, (size_t)record->captured_length * 2U);
    for (uint16_t index = 0; index < record->captured_length; index++) {
        uint8_t byte = record->pdu[index];
        output[(size_t)index * 2U] = hex_digits[byte >> 4];
        output[(size_t)index * 2U + 1U] = hex_digits[byte & 0x0fU];
    }
}

static mp_obj_t att_trace_record_object(
        const coffee_scale_att_trace_record_t *record) {
    vstr_t hex;
    vstr_init(&hex, (size_t)record->captured_length * 2U + 1U);
    att_trace_append_pdu_hex(&hex, record);
    mp_obj_t pdu_hex = mp_obj_new_str_from_vstr(&hex);
    const char *direction = record->direction == COFFEE_SCALE_ATT_TRACE_TX ?
        "tx" : "rx";
    mp_obj_t result = mp_obj_new_dict(0);
    put(result, MP_QSTR_time_us, mp_obj_new_int_from_ull(record->time_us));
    put(result, MP_QSTR_direction,
        mp_obj_new_str(direction, strlen(direction)));
    put(result, MP_QSTR_connection_handle,
        mp_obj_new_int(record->connection_handle));
    put(result, MP_QSTR_connection_generation,
        mp_obj_new_int_from_uint(record->connection_generation));
    put(result, MP_QSTR_cid, mp_obj_new_int(record->cid));
    put(result, MP_QSTR_pdu_length,
        mp_obj_new_int_from_uint(record->pdu_length));
    put(result, MP_QSTR_captured_length,
        mp_obj_new_int(record->captured_length));
    put(result, MP_QSTR_result, mp_obj_new_int(record->result));
    put(result, MP_QSTR_flags, mp_obj_new_int(record->flags));
    put(result, MP_QSTR_truncated, mp_obj_new_bool(
        (record->flags & COFFEE_SCALE_ATT_TRACE_FLAG_TRUNCATED) != 0));
    put(result, MP_QSTR_copy_failed, mp_obj_new_bool(
        (record->flags & COFFEE_SCALE_ATT_TRACE_FLAG_COPY_FAILED) != 0));
    put(result, MP_QSTR_result_pending, mp_obj_new_bool(
        (record->flags & COFFEE_SCALE_ATT_TRACE_FLAG_RESULT_PENDING) != 0));
    put(result, MP_QSTR_no_pdu, mp_obj_new_bool(
        (record->flags & COFFEE_SCALE_ATT_TRACE_FLAG_NO_PDU) != 0));
    put(result, MP_QSTR_pdu_hex, pdu_hex);
    return result;
}

static mp_obj_t coffee_ble_att_trace_page(mp_obj_t capture_obj,
                                          mp_obj_t cursor_obj) {
    mp_int_t capture_value = mp_obj_get_int(capture_obj);
    mp_int_t cursor_value = mp_obj_get_int(cursor_obj);
    if (capture_value <= 0 || (uint64_t)capture_value > UINT32_MAX ||
        cursor_value < 0 || (uint64_t)cursor_value > UINT32_MAX) {
        mp_raise_ValueError(MP_ERROR_TEXT("invalid ATT trace page cursor"));
    }
    uint32_t capture_id = (uint32_t)capture_value;
    uint32_t cursor = (uint32_t)cursor_value;
    coffee_ble_att_trace_page_data_t *page_data =
        m_new_obj(coffee_ble_att_trace_page_data_t);
    portENTER_CRITICAL(&owner_mux);
    bool valid = coffee_scale_att_trace_read(capture_id, cursor,
        &page_data->record, &page_data->page);
    portEXIT_CRITICAL(&owner_mux);
    if (!valid) {
        m_del_obj(coffee_ble_att_trace_page_data_t, page_data);
        mp_raise_ValueError(MP_ERROR_TEXT(
            "ATT trace capture id or cursor is stale"));
    }

    mp_obj_t result = mp_obj_new_dict(0);
    put(result, MP_QSTR_capture_id, mp_obj_new_int_from_uint(capture_id));
    put(result, MP_QSTR_cursor, mp_obj_new_int_from_uint(cursor));
    put(result, MP_QSTR_next_cursor, mp_obj_new_int_from_uint(page_data->page.next));
    const char *state = coffee_scale_att_trace_state_name(
        page_data->page.state);
    put(result, MP_QSTR_state, mp_obj_new_str(state, strlen(state)));
    put(result, MP_QSTR_at_end, mp_obj_new_bool(page_data->page.at_end));
    put(result, MP_QSTR_complete, mp_obj_new_bool(page_data->page.complete));
    put(result, MP_QSTR_record,
        !page_data->page.has_record ? mp_const_none : att_trace_record_object(&page_data->record));
    m_del_obj(coffee_ble_att_trace_page_data_t, page_data);
    return result;
}
static MP_DEFINE_CONST_FUN_OBJ_2(coffee_ble_att_trace_page_obj,
                                 coffee_ble_att_trace_page);

static mp_obj_t coffee_ble_link_diagnostics(void) {
    coffee_scale_link_diag_snapshot_t snapshot;
    portENTER_CRITICAL(&owner_mux);
    coffee_scale_link_diag_snapshot(&snapshot);
    portEXIT_CRITICAL(&owner_mux);
    coffee_scale_link_diag_sort_snapshot(&snapshot);
    return link_diagnostics_object(&snapshot);
}
