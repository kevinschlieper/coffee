static mp_obj_t candidate_object(const scale_candidate_t *candidate,
                                uint8_t candidate_id, uint32_t generation) {
    mp_obj_t item = mp_obj_new_dict(0);
    char address[18];
    format_address(candidate->address, address);
    put(item, MP_QSTR_candidate_id, mp_obj_new_int(candidate_id));
    put(item, MP_QSTR_scan_generation, mp_obj_new_int_from_uint(generation));
    put(item, MP_QSTR_address, mp_obj_new_str(address, 17));
    put(item, MP_QSTR_address_type, mp_obj_new_int(candidate->address_type));
    put(item, MP_QSTR_rssi, mp_obj_new_int(candidate->rssi));
    put(item, MP_QSTR_name, mp_obj_new_str(candidate->name,
                                            strlen(candidate->name)));
    put(item, MP_QSTR_service_uuid, mp_obj_new_int(0x0FFE));
    return item;
}

static mp_obj_t status_object(void) {
    coffee_scale_report_t report = {0};
    uint32_t deadline_ms = coffee_scale_report(ESP_ERR_TIMEOUT, &report);
    mp_obj_t result = mp_obj_new_dict(0);
    put(result, MP_QSTR_state, state_name(report.lifecycle.status.state));
    put(result, MP_QSTR_stage, stage_name(report.lifecycle.status.stage));
    put(result, MP_QSTR_stage_age_ms, mp_obj_new_int_from_ull(report.stage_age));
    put(result, MP_QSTR_startup_elapsed_ms,
        report.lifecycle.startup_us == 0 ? mp_const_none : mp_obj_new_int_from_ull(report.startup_age));
    put(result, MP_QSTR_startup_deadline_ms,
        mp_obj_new_int(deadline_ms));
    put(result, MP_QSTR_start_requested, mp_obj_new_bool(report.lifecycle.status.start_requested));
    put(result, MP_QSTR_error_code, mp_obj_new_int(report.lifecycle.status.error_code));
    put(result, MP_QSTR_last_error_code, mp_obj_new_int(report.lifecycle.runtime_error));
    put(result, MP_QSTR_last_error_stage, stage_name(report.lifecycle.runtime_stage));
    put(result, MP_QSTR_connected, mp_obj_new_bool(report.connected));
    put(result, MP_QSTR_gatt_phase,
        mp_obj_new_str(gatt_phase_name(report.phase),
                       strlen(gatt_phase_name(report.phase))));
    put(result, MP_QSTR_gatt_service_start_handle, mp_obj_new_int(report.handles.service_start));
    put(result, MP_QSTR_gatt_service_end_handle, mp_obj_new_int(report.handles.service_end));
    put(result, MP_QSTR_gatt_notify_definition_handle,
        mp_obj_new_int(report.handles.notify_definition));
    put(result, MP_QSTR_gatt_notify_value_handle, mp_obj_new_int(report.handles.notify));
    put(result, MP_QSTR_gatt_notify_end_handle, mp_obj_new_int(report.handles.notify_end));
    put(result, MP_QSTR_gatt_command_value_handle, mp_obj_new_int(report.handles.command));
    put(result, MP_QSTR_gatt_cccd_handle, mp_obj_new_int(report.handles.cccd));
    put(result, MP_QSTR_notification_callbacks_seen,
        mp_obj_new_int_from_uint(report.notices.callbacks));
    put(result, MP_QSTR_notification_route_matches,
        mp_obj_new_int_from_uint(report.notices.matches));
    put(result, MP_QSTR_notification_route_rejections,
        mp_obj_new_int_from_uint(report.notices.rejections));
    put(result, MP_QSTR_notification_copy_failures,
        mp_obj_new_int_from_uint(report.notices.copies_failed));
    put(result, MP_QSTR_notification_handoff_failures,
        mp_obj_new_int_from_uint(report.notices.handoffs_failed));
#ifdef COFFEE_BLE_ATT_RX_DIAG
    put(result, MP_QSTR_att_notify_ingress_count,
        mp_obj_new_int_from_uint(report.notices.ingress));
    put(result, MP_QSTR_att_notify_ingress_connection_handle,
        mp_obj_new_int(report.notices.ingress_connection));
    put(result, MP_QSTR_att_notify_ingress_attribute_handle,
        mp_obj_new_int(report.notices.ingress_attribute));
    mp_obj_t att_rx = mp_obj_new_dict(0);
    put(att_rx, MP_QSTR_att_rx_total,
        mp_obj_new_int_from_uint(report.diagnostics.receive.all));
    put(att_rx, MP_QSTR_att_rx_notify,
        mp_obj_new_int_from_uint(report.diagnostics.receive.notify));
    put(att_rx, MP_QSTR_att_rx_indicate,
        mp_obj_new_int_from_uint(report.diagnostics.receive.indicate));
    put(att_rx, MP_QSTR_att_rx_multi_notify,
        mp_obj_new_int_from_uint(report.diagnostics.receive.multi_notify));
    put(att_rx, MP_QSTR_att_rx_gatt_response,
        mp_obj_new_int_from_uint(report.diagnostics.receive.gatt_response));
    put(att_rx, MP_QSTR_att_rx_other,
        mp_obj_new_int_from_uint(report.diagnostics.receive.other));
    put(att_rx, MP_QSTR_att_rx_notify_pullup_failures,
        mp_obj_new_int_from_uint(report.diagnostics.receive.notify_pullup_failures));
    put(att_rx, MP_QSTR_att_rx_last_connection_handle,
        report.diagnostics.receive.all == 0 ? mp_const_none :
        mp_obj_new_int(report.diagnostics.receive.last_connection_handle));
    put(att_rx, MP_QSTR_att_rx_last_opcode,
        report.diagnostics.receive.all == 0 ? mp_const_none :
        mp_obj_new_int(report.diagnostics.receive.last_opcode));
    put(att_rx, MP_QSTR_att_rx_last_bucket,
        report.diagnostics.receive.all == 0 ? mp_const_none :
        mp_obj_new_str(coffee_scale_att_rx_diag_bucket(report.diagnostics.receive.last_bucket),
                       strlen(coffee_scale_att_rx_diag_bucket(report.diagnostics.receive.last_bucket))));
    put(att_rx, MP_QSTR_att_rx_pullup_connection_handle,
        report.diagnostics.receive.notify_pullup_failures == 0 ? mp_const_none :
        mp_obj_new_int(report.diagnostics.receive.notify_pullup_connection_handle));
    put(att_rx, MP_QSTR_att_rx_pullup_result,
        report.diagnostics.receive.notify_pullup_failures == 0 ? mp_const_none :
        mp_obj_new_int(report.diagnostics.receive.notify_pullup_result));
    put(result, MP_QSTR_att_rx, att_rx);
    put(result, MP_QSTR_cccd_readback_started,
        mp_obj_new_bool(report.diagnostics.readback.started));
    put(result, MP_QSTR_cccd_readback_result_seen,
        mp_obj_new_bool(report.diagnostics.readback.seen));
    put(result, MP_QSTR_cccd_readback_status,
        mp_obj_new_int(report.diagnostics.readback.status));
    put(result, MP_QSTR_cccd_readback_copy_status,
        mp_obj_new_int(report.diagnostics.readback.copy_status));
    put(result, MP_QSTR_cccd_readback_length,
        mp_obj_new_int(report.diagnostics.readback.length));
    put(result, MP_QSTR_cccd_readback_connection_handle,
        mp_obj_new_int(report.diagnostics.readback.connection));
    put(result, MP_QSTR_cccd_readback_attribute_handle,
        mp_obj_new_int(report.diagnostics.readback.attribute));
    put(result, MP_QSTR_cccd_readback_byte0,
        mp_obj_new_int(report.diagnostics.readback.value[0]));
    put(result, MP_QSTR_cccd_readback_byte1,
        mp_obj_new_int(report.diagnostics.readback.value[1]));
    put(result, MP_QSTR_att_mtu, report.diagnostics.mtu == 0 ?
        mp_const_none : mp_obj_new_int(report.diagnostics.mtu));
    put(result, MP_QSTR_diagnostic_command_cccd_handle,
        report.diagnostics.descriptor == 0 ? mp_const_none :
        mp_obj_new_int(report.diagnostics.descriptor));
    mp_obj_t diagnostic = mp_obj_new_dict(0);
    put(diagnostic, MP_QSTR_admitted, mp_obj_new_bool(
        report.diagnostics.probe.kind != COFFEE_SCALE_DIAG_PROBE_NONE));
    put(diagnostic, MP_QSTR_kind, mp_obj_new_str(
        diagnostic_probe_kind_name(report.diagnostics.probe.kind),
        strlen(diagnostic_probe_kind_name(report.diagnostics.probe.kind))));
    put(diagnostic, MP_QSTR_state, mp_obj_new_str(
        diagnostic_probe_state_name(report.diagnostics.probe.state),
        strlen(diagnostic_probe_state_name(report.diagnostics.probe.state))));
    put(diagnostic, MP_QSTR_request_id,
        mp_obj_new_int_from_uint(report.diagnostics.probe.request_id));
    put(diagnostic, MP_QSTR_connection_generation,
        mp_obj_new_int_from_uint(report.diagnostics.probe.generation));
    put(diagnostic, MP_QSTR_connection_handle,
        mp_obj_new_int(report.diagnostics.probe.connection));
    put(diagnostic, MP_QSTR_status,
        mp_obj_new_int(report.diagnostics.probe.status));
    put(diagnostic, MP_QSTR_value,
        mp_obj_new_int(report.diagnostics.probe.value));
    put(result, MP_QSTR_diagnostic_probe, diagnostic);
    mp_obj_t link_status = mp_obj_new_dict(0);
    put(link_status, MP_QSTR_capacity,
        mp_obj_new_int(COFFEE_SCALE_LINK_DIAG_CAPACITY));
    put(link_status, MP_QSTR_count, mp_obj_new_int(report.diagnostics.link.count));
    put(link_status, MP_QSTR_overwritten,
        mp_obj_new_int_from_uint(report.diagnostics.link.overwritten));
    put(link_status, MP_QSTR_next_sequence,
        mp_obj_new_int_from_uint(report.diagnostics.link.next_sequence));
    mp_obj_t pending_termination = mp_obj_new_dict(0);
    put(pending_termination, MP_QSTR_active,
        mp_obj_new_bool(report.diagnostics.link.pending_active));
    if (report.diagnostics.link.pending_active) {
        const char *origin = coffee_scale_link_diag_origin_name(
            report.diagnostics.link.pending_origin);
        put(pending_termination, MP_QSTR_origin,
            mp_obj_new_str(origin, strlen(origin)));
        put(pending_termination, MP_QSTR_requested_reason,
            mp_obj_new_int(report.diagnostics.link.pending_reason));
        put(pending_termination, MP_QSTR_conn_handle,
            mp_obj_new_int(report.diagnostics.link.pending_connection_handle));
        put(pending_termination, MP_QSTR_generation,
            mp_obj_new_int_from_uint(report.diagnostics.link.pending_generation));
        put(pending_termination, MP_QSTR_sequence,
            mp_obj_new_int_from_uint(report.diagnostics.link.pending_sequence));
    }
    put(link_status, MP_QSTR_pending_termination, pending_termination);
    put(result, MP_QSTR_link_diagnostics, link_status);
#endif
    put(result, MP_QSTR_last_notification_connection_handle,
        mp_obj_new_int(report.notices.connection));
    put(result, MP_QSTR_last_notification_attribute_handle,
        mp_obj_new_int(report.notices.attribute));
    put(result, MP_QSTR_last_notification_length,
        mp_obj_new_int(report.notices.length));
    put(result, MP_QSTR_last_notification_reason,
        mp_obj_new_str(notify_reason_name(report.notices.reason),
                       strlen(notify_reason_name(report.notices.reason))));
    put(result, MP_QSTR_reconnect_attempts, mp_obj_new_int(report.lifecycle.status.reconnect_attempts));
    put(result, MP_QSTR_connection_generation,
        mp_obj_new_int_from_uint(report.generation));
    put(result, MP_QSTR_scan_generation, mp_obj_new_int_from_uint(report.scan));
    mp_obj_t candidate_list = mp_obj_new_list(0, NULL);
    for (uint8_t index = 0; index < report.count; index++) {
        mp_obj_list_append(candidate_list,
                           candidate_object(&report.rows[index], index,
                                            report.scan));
    }
    put(result, MP_QSTR_candidates, candidate_list);
    put(result, MP_QSTR_selected_device, mp_const_none);
    if (report.selected) {
        char address[18];
        format_address(report.peer.val, address);
        mp_obj_t device = mp_obj_new_dict(0);
        put(device, MP_QSTR_address, mp_obj_new_str(address, 17));
        put(device, MP_QSTR_address_type, mp_obj_new_int(report.peer.type));
        put(result, MP_QSTR_selected_device, device);
    }
    put(result, MP_QSTR_sample_valid, mp_obj_new_bool(report.sample.valid));
    put(result, MP_QSTR_sample_fresh, mp_obj_new_bool(report.fresh));
    put(result, MP_QSTR_sample_age_ms, report.sample.valid ?
        mp_obj_new_int_from_ull(report.sample_age) : mp_const_none);
    put(result, MP_QSTR_sample_received_us, report.sample.valid ?
        mp_obj_new_int_from_ull(report.sample.received_us) : mp_const_none);
    put(result, MP_QSTR_sample_sequence, mp_obj_new_int_from_uint(report.sample.sequence));
    put(result, MP_QSTR_sample_generation, mp_obj_new_int_from_uint(report.sample.generation));
    put(result, MP_QSTR_weight_cg, report.sample.valid ?
        mp_obj_new_int(report.sample.decoded.weight_cg) : mp_const_none);
    put(result, MP_QSTR_filtered_weight_cg, report.sample.valid ?
        mp_obj_new_int(report.sample.filtered_weight_cg) : mp_const_none);
    put(result, MP_QSTR_reported_flow_cg_s, report.sample.valid ?
        mp_obj_new_int(report.sample.decoded.flow_cg_s) : mp_const_none);
    put(result, MP_QSTR_scale_timer_ms, report.sample.valid ?
        mp_obj_new_int_from_uint(report.sample.decoded.scale_timer_ms) : mp_const_none);
    put(result, MP_QSTR_display_unit_code, report.sample.valid ?
        mp_obj_new_int(report.sample.decoded.display_unit_code) : mp_const_none);
    put(result, MP_QSTR_battery_percent, report.sample.valid ?
        mp_obj_new_int(report.sample.decoded.battery_percent) : mp_const_none);
    put(result, MP_QSTR_smoothing, report.sample.valid ?
        mp_obj_new_int(report.sample.decoded.smoothing) : mp_const_none);
    put(result, MP_QSTR_raw_byte_18, report.sample.valid ?
        mp_obj_new_int(report.sample.decoded.raw_byte_18) : mp_const_none);
    put(result, MP_QSTR_invalid_frames, mp_obj_new_int_from_uint(report.sample.invalid_frames));
    put(result, MP_QSTR_stale_generation_frames,
        mp_obj_new_int_from_uint(report.sample.stale_generation_frames));
    put(result, MP_QSTR_lost_frames, mp_obj_new_int_from_uint(report.sample.lost_frames));
    put(result, MP_QSTR_callback_event_drops, mp_obj_new_int_from_uint(report.events));
    put(result, MP_QSTR_advertisement_drops, mp_obj_new_int_from_uint(report.advertisements));
    mp_obj_t tare_object = mp_obj_new_dict(0);
    put(tare_object, MP_QSTR_request_id, mp_obj_new_int_from_uint(report.tare.id));
    put(tare_object, MP_QSTR_state, mp_obj_new_str(tare_state_string((tare_state_t)report.tare.state),
                                            strlen(tare_state_string((tare_state_t)report.tare.state))));
    put(tare_object, MP_QSTR_acknowledged_request_id,
        mp_obj_new_int_from_uint(report.tare.acknowledged));
    put(tare_object, MP_QSTR_transport_status, mp_obj_new_int(report.tare.result));
    put(tare_object, MP_QSTR_started_us, report.tare.started_us == 0 ? mp_const_none :
        mp_obj_new_int_from_ull(report.tare.started_us));
    put(tare_object, MP_QSTR_completed_us, report.tare.completed_us == 0 ? mp_const_none :
        mp_obj_new_int_from_ull(report.tare.completed_us));
    put(result, MP_QSTR_tare, tare_object);
    mp_obj_t brew_timer = mp_obj_new_dict(0);
    const char *brew_timer_state = coffee_bookoo_timer_state_name(
        report.timer.state);
    const char *brew_timer_command = coffee_bookoo_timer_command_name(
        report.timer.last_command);
    const char *brew_timer_physical =
        report.timer.last_command == COFFEE_BOOKOO_TIMER_COMMAND_NONE ?
            "not_attempted" : "unconfirmed";
    put(brew_timer, MP_QSTR_state,
        mp_obj_new_str(brew_timer_state, strlen(brew_timer_state)));
    put(brew_timer, MP_QSTR_command,
        mp_obj_new_str(brew_timer_command, strlen(brew_timer_command)));
    put(brew_timer, MP_QSTR_reset_state, mp_obj_new_str(
        coffee_bookoo_timer_command_state_name(report.timer.reset_state),
        strlen(coffee_bookoo_timer_command_state_name(
            report.timer.reset_state))));
    put(brew_timer, MP_QSTR_start_state, mp_obj_new_str(
        coffee_bookoo_timer_command_state_name(report.timer.start_state),
        strlen(coffee_bookoo_timer_command_state_name(
            report.timer.start_state))));
    put(brew_timer, MP_QSTR_stop_state, mp_obj_new_str(
        coffee_bookoo_timer_command_state_name(report.timer.stop_state),
        strlen(coffee_bookoo_timer_command_state_name(
            report.timer.stop_state))));
    put(brew_timer, MP_QSTR_reason, mp_obj_new_str(
        coffee_bookoo_timer_reason_name(report.timer.reason),
        strlen(coffee_bookoo_timer_reason_name(report.timer.reason))));
    put(brew_timer, MP_QSTR_shot_id, report.timer.shot_id[0] == '\0' ?
        mp_const_none : mp_obj_new_str(report.timer.shot_id,
            strlen(report.timer.shot_id)));
    put(brew_timer, MP_QSTR_lifecycle_epoch,
        mp_obj_new_int_from_uint(report.timer.lifecycle_epoch));
    put(brew_timer, MP_QSTR_connection_generation,
        mp_obj_new_int_from_uint(report.timer.connection_generation));
    put(brew_timer, MP_QSTR_request_id,
        mp_obj_new_int_from_uint(report.timer.request_id));
    put(brew_timer, MP_QSTR_last_transport_status,
        mp_obj_new_int(report.timer.transport_status));
    put(brew_timer, MP_QSTR_physical_confirmation,
        mp_obj_new_str(brew_timer_physical, strlen(brew_timer_physical)));
    put(brew_timer, MP_QSTR_phase_at_us,
        report.timer.phase_at_us == 0 ? mp_const_none :
        mp_obj_new_int_from_ull(report.timer.phase_at_us));
    put(brew_timer, MP_QSTR_phase_boundary_us,
        report.timer.phase_boundary_us == 0 ? mp_const_none :
        mp_obj_new_int_from_ull(report.timer.phase_boundary_us));
    put(brew_timer, MP_QSTR_machine_end_us,
        report.timer.machine_end_us == 0 ? mp_const_none :
        mp_obj_new_int_from_ull(report.timer.machine_end_us));
    put(brew_timer, MP_QSTR_submitted_us,
        report.timer.submitted_us == 0 ? mp_const_none :
        mp_obj_new_int_from_ull(report.timer.submitted_us));
    put(brew_timer, MP_QSTR_last_completed_us,
        report.timer.completed_us == 0 ? mp_const_none :
        mp_obj_new_int_from_ull(report.timer.completed_us));
    put(brew_timer, MP_QSTR_connection_ready_at_us,
        report.ready_at == 0 ? mp_const_none :
        mp_obj_new_int_from_ull(report.ready_at));
    put(brew_timer, MP_QSTR_event_queue_drops,
        mp_obj_new_int_from_uint(report.timer_drops));
    put(result, MP_QSTR_brew_timer, brew_timer);
    mp_obj_t resources = mp_obj_new_dict(0);
    put(resources, MP_QSTR_internal_free_bytes,
        mp_obj_new_int_from_uint(report.internal.free_bytes));
    put(resources, MP_QSTR_internal_largest_free_block,
        mp_obj_new_int_from_uint(report.internal.largest));
    put(resources, MP_QSTR_psram_free_bytes, mp_obj_new_int_from_uint(report.external.free_bytes));
    put(resources, MP_QSTR_psram_largest_free_block,
        mp_obj_new_int_from_uint(report.external.largest));
    put(resources, MP_QSTR_start_internal_free_bytes,
        mp_obj_new_int_from_uint(report.memory.internal.free_bytes));
    put(resources, MP_QSTR_start_internal_largest_free_block,
        mp_obj_new_int_from_uint(report.memory.internal.largest));
    put(resources, MP_QSTR_start_psram_free_bytes,
        mp_obj_new_int_from_uint(report.memory.external.free_bytes));
    put(resources, MP_QSTR_start_psram_largest_free_block,
        mp_obj_new_int_from_uint(report.memory.external.largest));
    bool init_checked = report.memory.nimble.attempted || report.memory.nimble.complete;
    bool init_returned = report.memory.nimble.attempted && report.memory.nimble.complete;
    put(resources, MP_QSTR_nimble_init_attempted,
        mp_obj_new_bool(report.memory.nimble.attempted));
    put(resources, MP_QSTR_nimble_init_complete,
        mp_obj_new_bool(report.memory.nimble.complete));
    put(resources, MP_QSTR_nimble_init_result, report.memory.nimble.complete ?
        mp_obj_new_int(report.memory.nimble.result) : mp_const_none);
    put(resources, MP_QSTR_nimble_init_dma_free_before_bytes, init_checked ?
        mp_obj_new_int_from_uint(report.memory.nimble.before_free) : mp_const_none);
    put(resources, MP_QSTR_nimble_init_dma_largest_before_bytes, init_checked ?
        mp_obj_new_int_from_uint(report.memory.nimble.before_largest) : mp_const_none);
    put(resources, MP_QSTR_nimble_init_dma_free_after_bytes, init_returned ?
        mp_obj_new_int_from_uint(report.memory.nimble.after_free) : mp_const_none);
    put(resources, MP_QSTR_nimble_init_dma_largest_after_bytes, init_returned ?
        mp_obj_new_int_from_uint(report.memory.nimble.after_largest) : mp_const_none);
    put(resources, MP_QSTR_host_task_stack_bytes,
        mp_obj_new_int(NIMBLE_HS_STACK_SIZE));
#if defined(CONFIG_BT_NIMBLE_MEM_ALLOC_MODE_EXTERNAL) && \
    CONFIG_BT_NIMBLE_MEM_ALLOC_MODE_EXTERNAL
    put(resources, MP_QSTR_host_allocator_external, mp_const_true);
#else
    put(resources, MP_QSTR_host_allocator_external, mp_const_false);
#endif
    put(result, MP_QSTR_resources, resources);
    return result;
}

static mp_obj_t coffee_ble_status(void) {
    return status_object();
}
