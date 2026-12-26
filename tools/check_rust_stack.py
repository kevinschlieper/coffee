"""Bound the linked Coffee Rust call graph on the ESP32-S3.

Track possible code addresses in the windowed ABI, joining facts at branches
and around loops until stable. No extrapolation from source-level frame sizes.
An unknown instruction, stack adjustment, target, or cycle blocks the build.
"""
from collections import deque
import hashlib
import os
from pathlib import Path
import re
import subprocess


# The pinned IDF ROM image contains jump veneers and the leaf implementations.
# The hash covers the veneers, auxiliary unaligned memcpy code and loop bodies.
ROM_SHA256 = "c0ce0f338d1de1bdc6efbef1591779a2a42c1ab7d759d3c6ae8ae63a7dd34cfd"
ROM_LEAVES = {
    # veneer      implementation  entry bytes
    0x400011E8: ("memset",   0x400570C8, 16),
    0x400011F4: ("memcpy",   0x40056F44, 16),
    0x40001200: ("memmove",  0x4005703C, 32),
    0x4000120C: ("memcmp", 0x40056EB0, 32),
    0x40001224: ("strncpy", 0x400557AC, 16),
    0x40001248: ("strlen", 0x40055698, 16),
    0x40001C38: ("_xtos_set_intlevel", 0x400559CC, 16),
    0x40002184: ("__adddf3", 0x400547C4, 16),
    0x400021B4: ("__ashldi3", 0x400560D8, 16),
    0x40002250: ("__divdf3", 0x40054B98, 16),
    0x4000225C: ("__divdi3", 0x400563A0, 32),
    0x40002274: ("__divsf3", 0x40056124, 16),
    0x4000228C: ("__eqdf2", 0x400336DC, 16),
    0x400022A4: ("__extendsfdf2", 0x40054E78, 16),
    0x400022C8: ("__fixdfdi", 0x40054D08, 16),
    0x400022D4: ("__fixdfsi", 0x40054CBC, 16),
    0x400022F8: ("__fixunsdfsi", 0x40054D74, 16),
    0x40002304: ("__fixunssfdi", 0x40054728, 16),
    0x4000231C: ("__floatdidf", 0x400562A4, 16),
    0x40002334: ("__floatsidf", 0x40056260, 16),
    0x4000234C: ("__floatundidf", 0x40056294, 16),
    0x40002358: ("__floatundisf", 0x400561CC, 16),
    0x40002364: ("__floatunsidf", 0x40056254, 16),
    0x40002388: ("__gedf2", 0x4003379C, 16),
    0x400023A0: ("__gtdf2", 0x40033710, 16),
    0x400023B8: ("__ledf2", 0x40033738, 16),
    0x400023DC: ("__ltdf2", 0x400337C4, 16),
    0x400023F4: ("__moddi3", 0x4005664C, 32),
    0x40002418: ("__muldf3", 0x400335C0, 32),
    0x4000246C: ("__nedf2", 0x400336DC, 16),
    0x40002478: ("__negdf2", 0x400334D0, 16),
    0x400024FC: ("__subdf3", 0x40054920, 16),
    0x4000252C: ("__truncdfsf2", 0x40054DD4, 16),
    0x40002544: ("__udivdi3", 0x400568FC, 32),
    0x40002574: ("__umoddi3", 0x40056B6C, 32),
    0x4000258C: ("__unorddf2", 0x40033828, 16),
}
MATH_HELPERS = {"log", "__ieee754_log", "pow", "__ieee754_pow", "fabs", "finite",
                "__math_oflow", "__math_uflow", "scalbn", "nan", "xflow", "with_errno",
                "expf", "__ieee754_expf", "finitef", "__math_oflowf", "__math_uflowf",
                "xflowf", "with_errnof", "__errno", "__getreent", "sqrt", "__ieee754_sqrt",
                "llround", "lrint", "powf", "__ieee754_powf", "fabsf", "scalbnf",
                "logf", "__ieee754_logf", "hypotf", "__ieee754_hypotf", "nanf"}
# Direct imports from the pump owner, including both ADC operations.
# Each call must resolve in the linked image and the pump task's own
# reachable graph must contain all of these targets.
PUMP_DRIVERS = {
    "coffee_bus_create", "coffee_bus_attach", "coffee_bus_remove", "coffee_bus_destroy",
    "coffee_bus_reset_pins", "coffee_bus_read", "coffee_bus_write", "coffee_bus_probe",
    "coffee_bus_invalid_state", "pump_pressure_start_conversion", "pump_pressure_read_conversion",
    "pump_clock", "pump_uart", "pump_preference", "pump_power_sample", "pump_delay", "pump_wait",
}
# Keep the per-call cap for all reusable entries, including the storage
# subroutines whose caller budgets depend on it. The brew task now owns
# the calculation previously behind a C call. Freeze its *entire* synchronous
# peak at the previous linked depth, including all platform descendants.
MAX_INTERNAL_BYTES = 880
# The panel now calls refresh and composition directly. Hold the full
# driver-inclusive path to the measured peak before removing C++ dispatch.
# The telemetry worker now calls the recorder directly. Freeze the entire
# path at the last verified depth with C++ dispatch in both configurations.
COMPLETE_TASK_CAPS = {"coffee_brew_task": 1952, "coffee_display_task": 3040,
                      "coffee_telemetry_task": 2240,
                      # Before Rust called history and shutdown directly,
                      # the driver-inclusive peaks were 2080 and 1488.
                      "coffee_uart_worker_task": 2080, "coffee_uart_supervisor_task": 1488}
# The old 224-byte schedule called back through C before re-entering an
# independently capped Rust operation. The direct Rust task must fit in
# their sum, with each operation still checked against MAX_INTERNAL_BYTES.
# Panel build 20261219220845 retained 400 + 32 + 128 + 272 bytes in
# task, invoke, panel service and render pass before entering composition.
INTERNAL_CAPS = {**COMPLETE_TASK_CAPS, "coffee_uart_worker_task": 2 * MAX_INTERNAL_BYTES,
                 "coffee_storage_task": 224 + MAX_INTERNAL_BYTES,
                 "coffee_display_task": 400 + 32 + 128 + 272 + MAX_INTERNAL_BYTES}
# In addition to the internal cap, check these workers a second time
# from their entry point with every native import expanded.
TASK_STACK = {"coffee_brew_task": 4096, "coffee_telemetry_task": 4096,
              "coffee_uart_worker_task": 5120, "coffee_uart_supervisor_task": 4096,
              "coffee_pump_task": 3584, "coffee_scale_task": 4096,
              "coffee_touch_task": 3072, "coffee_display_task": 4096}
JOURNAL_READ = {"coffee_journal_open", "coffee_journal_read", "coffee_journal_tail",
                "coffee_journal_close"}
JOURNAL_WRITE = {"coffee_journal_write", "coffee_journal_flush", "coffee_journal_sync"}
IMAGE_HASH = {"coffee_image_hash_" + operation for operation in ("start", "update", "end", "free")}
SLOT_DRIVERS = JOURNAL_READ | JOURNAL_WRITE | IMAGE_HASH | {
    "coffee_queue_take",
    "coffee_slot_lock", "coffee_slot_clock", "coffee_slot_free",
    "coffee_slot_remove", "coffee_slot_open", "coffee_slot_unbuffered",
    "coffee_slot_write", "coffee_slot_sync", "coffee_slot_close",
    "coffee_slot_main", "coffee_slot_release_id",
    "coffee_slot_alloc", "coffee_stage_directory", "coffee_stage_size",
    "coffee_stage_reader", "coffee_stage_read", "coffee_stage_open", "coffee_stage_discard",
    "coffee_stage_rename", "coffee_stage_dma",
    "coffee_stage_metrics",
    "coffee_rtc_context_read", "coffee_rtc_context_commit",
    "coffee_stage_running", "coffee_slot_recovery", "coffee_stage_verify",
    "coffee_stage_state", "coffee_stage_wait",
    "coffee_watch_clock", "coffee_slot_mark_valid",
    "coffee_slot_read", "coffee_slot_select_recovery", "coffee_slot_restart",
    "coffee_slot_yield", "coffee_storage_transition",
}
NVS_READ = {"coffee_kv_open", "coffee_kv_blob", "nvs_close"}
NVS_WRITE = {"coffee_kv_open", "nvs_set_blob", "nvs_set_u64", "nvs_commit", "nvs_close"}
QUEUE = {"coffee_queue_" + op for op in ("available", "send", "pause")}
PRODUCERS = {"coffee_usb_receive_open", "coffee_usb_receive_next"} | {"coffee_data_plane_ota_" + op for op in (
    "upload_begin", "candidate_restore", "upload_stream", "upload_complete", "activate",
    "confirm_boot",
)} | {"coffee_data_plane_usb_ota_poc_" + op for op in (
    "http_receive_begin", "http_receive_stream", "http_receive_complete",
    "http_receive_abort", "provision", "activate", "activate_expected",
)}
UART_BOOT_IO = {"coffee_uart_" + op for op in (
    "core_storage", "events", "mutex", "claim", "release", "spawn",
)}
DISPLAY_GEOMETRY = "coffee::display::rotation_adapter::geometry"
DISPLAY_CAPTURE_IO = {"coffee_display_capture_" + op for op in (
    "lock", "unlock", "alloc", "rgb",
)} | {"coffee_slot_lock", "coffee_slot_clock"}
DISPLAY_LAYOUT_IO = {"coffee_layout_" + op for op in (
    "allocate", "lock", "unlock",
)} | {"coffee_slot_lock", "coffee_slot_clock"}
DISPLAY_LAYOUT = {
    "coffee_data_plane_display_ui_error": {"coffee_slot_lock"},
    "coffee::display::mailbox_adapter::open": {"coffee_layout_allocate", "coffee_slot_lock"},
    "coffee_layout_validate": {DISPLAY_GEOMETRY, "coffee_slot_lock"},
    "coffee_layout_submit": {
        "coffee_layout_lock", "coffee_layout_unlock", "coffee_slot_clock", "coffee_slot_lock",
        DISPLAY_GEOMETRY},
}
DISPLAY_CAPTURE = {"coffee_data_plane_display_capture_" + op for op in (
    "request", "status", "read", "release",
)}
START_IO = {"coffee_start_" + op for op in (
    "capture_lock", "ui_lock", "target",
    "reserve", "release", "storage", "gate",
    "reader", "wait", "touch", "display", "pump",
    "heap",
)} | {"coffee_wake_create",
     "coffee_display_capture_lock", "coffee_display_capture_unlock"}
START_JOURNAL = {
    "coffee_startup_diagnostics_begin_early", "coffee_startup_diagnostics_compile_enter",
    "coffee_startup_diagnostics_compile_return", "coffee_data_plane_startup_confirmed",
}
START_RECORD = {"coffee::startup::" + op for op in (
    "fail", "begin", "flush", "started", "checkpoint",
)}
START_DRIVERS = {"coffee_diagnostic_" + op for op in (
    "create", "take", "give", "stack", "heap", "clock", "open", "missing",
)} | {"esp_reset_reason", "coffee_rtc_context_read",
     "nvs_get_blob", "nvs_get_u32", "nvs_set_u32", "nvs_set_blob", "nvs_commit", "nvs_close"}
DIRECT_IMPORTS = PUMP_DRIVERS | {
    *START_IO, *START_DRIVERS,
    *DISPLAY_CAPTURE_IO, *DISPLAY_LAYOUT_IO,
    "coffee_panel_service",
    "coffee_touch_signal", "coffee_touch_ticks", "coffee_touch_delay",
    "coffee_touch_pause", "coffee_touch_sample",
    "coffee_cpu_allocate", "coffee_cpu_collect", "coffee_cpu_task_number",
    *UART_BOOT_IO, "coffee_profile_read", "coffee_profile_release",
    *QUEUE,
    *SLOT_DRIVERS, *NVS_READ, *NVS_WRITE, "nvs_get_u64",
    "storage_task_id",
    "coffee_sql_file", "coffee_sql_heap", "coffee_sql_stage",
    "sqlite3_config", "sqlite3_initialize",
    "sqlite3_open_v2", "sqlite3_db_config", "sqlite3_limit", "sqlite3_busy_timeout",
    "sqlite3_extended_result_codes", "sqlite3_changes", "sqlite3_extended_errcode",
    "sqlite3_errmsg", "sqlite3_errstr",
    "sqlite3_get_autocommit", "sqlite3_close", "sqlite3_shutdown",
    "coffee_sql_free",
    "sqlite3_prepare_v2", "sqlite3_finalize", "sqlite3_step",
    "sqlite3_reset", "sqlite3_clear_bindings",
    "sqlite3_bind_int64", "sqlite3_bind_double",
    "sqlite3_bind_blob", "sqlite3_bind_text", "sqlite3_column_int64",
    "sqlite3_column_type", "sqlite3_column_text",
    "sqlite3_column_double", "sqlite3_column_blob", "sqlite3_column_bytes",
    "coffee_watch_clock", "coffee_watch_spawn", "coffee_watch_wait", "coffee_watch_delete",
    "coffee_watch_refused", "coffee_watch_expired", "coffee_watch_running", "coffee_watch_release",
    "coffee_rtc_slot_read", "coffee_rtc_slot_commit", "esp_restart",
    "coffee_watch_announce", "coffee_panic_record_prepare_boot", "coffee_canvas_draw", "coffee_display_primitive", "coffee_display_wall", "coffee_display_wifi",
    "coffee_net_current", "coffee_net_limit", "coffee_net_clock",
    "coffee_net_alloc", "coffee_net_free", "coffee_net_queue", "coffee_net_delete_queue",
    "coffee_net_send", "coffee_net_receive", "coffee_net_select", "coffee_net_read",
    "coffee_net_spawn", "coffee_net_delete_task", "coffee_net_park",
    "coffee_uart_set_bits", "coffee_uart_wait_bits", "coffee_workspace_wake_retry",
    "coffee_workspace_firmware", "coffee_workspace_transport",
    "coffee_brew_spawn", "coffee_brew_create_mutex", "coffee_brew_delete_mutex", "coffee_uart_clear_bits",
    "coffee_brew_stack_free", "coffee_brew_try_lock", "coffee_brew_unlock", "coffee_brew_pause",
    "coffee_uart_binary", "coffee_uart_drop_binary", "coffee_uart_give", "coffee_uart_take", "idf_create_worker",
    "coffee_uart_send_command", "coffee_uart_write_chunk", "coffee_uart_read_chunk",
    "coffee_uart_worker_time", "coffee_uart_worker_free", "coffee_uart_wait_tick", "coffee_uart_supervisor_io", "coffee_uart_lock_state",
    "coffee_uart_pending_rx", "coffee_uart_pop_command", "uart_port_io", "coffee_uart_select",
    "coffee_uart_receive_command", "coffee_uart_receive_event",
    "coffee_telemetry_depth",
    "coffee_event_space", "coffee_event_send",
    "coffee_failure_volume",
    "coffee_storage_read", "coffee_wake_give",
    "coffee_sd_bus", "coffee_sd_mount", "coffee_sd_info", "coffee_sd_logs",
    "coffee_sd_error_name",
    "coffee_dir_open", "coffee_dir_entry", "coffee_dir_close", "coffee_file_exists",
    "coffee_file_read", "coffee_file_write",
    "coffee_log_send", "coffee_log_receive",
    "sdmmc_get_status", "esp_vfs_fat_sdcard_unmount",
    "coffee_file_size", "coffee_file_seek", "coffee_file_open", "coffee_file_remove",
    "fwrite", "fflush", "fileno", "fsync", "fclose", "ftell", "fgetc", "fputc", "rename",
    "coffee_storage_receive",
    "coffee_storage_stack_free", "coffee_storage_warning", "coffee_storage_wait",
    "coffee_storage_directory",
    "coffee_query_send", "coffee_query_allocate",
    "coffee_status_shots",
    "coffee_history_lock", "coffee_history_allocate", "coffee_history_free",
    "coffee_capture_read_pref", "coffee_capture_write_pref",
    "coffee_telemetry_offer", "coffee_telemetry_receive", "coffee_telemetry_signal",
    "coffee_wake_take",
    "coffee_record_clock", "coffee_record_wall",
    "gatt_exchange_mtu", "gatt_discover_service", "gatt_discover_characteristics",
    "gatt_discover_descriptors", "gatt_write_cccd",
    "coffee_scale_host_wait",
    "coffee_scale_startup", "coffee_scale_service",
    "coffee_scale_tare_enter", "coffee_scale_leave",
    "coffee_scale_pipeline_enter", "coffee_scale_pipeline_leave",
    "coffee_scale_lifecycle_enter", "coffee_scale_send_request_locked",
    "coffee_scale_current_manager",
    "coffee_trace_allocate", "coffee_trace_release", "coffee_trace_terminate",
    "coffee_scale_actual",
    "coffee_scale_heap", "coffee_scale_buffer", "coffee_scale_free_buffer",
    "coffee_scale_create_queue", "coffee_scale_delete_queue",
    "coffee_scale_queue_depth", "coffee_scale_take_request", "coffee_scale_take_callback",
    "coffee_scale_timer_create", "coffee_scale_timer_arm", "coffee_scale_timer_stop",
    "coffee_scale_launch_manager",
    "coffee_scale_send_callback", "coffee_scale_packet_copy", "coffee_scale_received_us", "coffee_scale_signal_manager",
    "coffee_capture_allocate", "coffee_capture_free",
    "coffee_brew_enter",
    "coffee_control_transmit", "coffee_control_hash", "coffee_uart_ticks",
    "coffee_uart_tick_count", "coffee_uart_wait_tx",
    "coffee_brew_leave",
    "coffee_mail_enter", "coffee_mail_leave",
    "coffee_brew_wake_tick",
    "coffee_brew_tick",
    "coffee_brew_wait",
    "coffee_record_random",
    "coffee_signal_take", "coffee_signal_give", "coffee_control_wait_tick",
    "coffee_pump_notify",
}


# The BLE diagnostic configuration links probe operations on demand.
DIAGNOSTICS = {
    "coffee_scale_att_rx_diag_bucket",
    "coffee_scale_att_rx_diag_dispatch",
    "coffee_scale_att_rx_diag_notify_pullup_failure",
    "coffee_scale_link_event",
    "coffee_scale_link_diag_kind_name",
    "coffee_scale_link_diag_origin_name",
    "coffee_scale_link_diag_snapshot",
    "coffee_trace_arm", "coffee_trace_stop", "coffee_trace_status", "coffee_trace_packet",
    "coffee_trace_fault", "coffee_trace_finish", "coffee_trace_timeout",
    "coffee_scale_birth",
    "coffee_scale_att_trace_read",
    "coffee_scale_att_trace_state_name",
    "coffee_scale_ingress",
    "coffee_scale_readback_reply",
    "coffee_scale_probe",
}
# Shared by the Rust, platform and storage checks. A private entry is
# identified by its complete module path in all three graphs.
OTA_EXECUTE = "coffee::ota::update_adapter::slot::execute"
OTA_MOUNT = "coffee::ota::usb::authority::mount"
DB_APPLY = "coffee::storage::sqlite_adapter::statements::connection::stage::apply"
DEBUG_STORE = "coffee::storage::sqlite_adapter::statements::connection::debug::persist"
DB_FIT_BEGIN = "coffee::storage::fit_adapter::begin"
DB_FIT_NEXT = "coffee::storage::fit_adapter::next"
STORAGE_TAKE = "coffee::storage::delivery_adapter::take"
STORAGE_DELIVER = "coffee::storage::delivery_adapter::deliver"
DB_START = "coffee::storage::request_adapter::worker::restore::start"
DB_QUERY = "coffee::storage::request_adapter::worker::query"

OTA_COMMON = {"coffee::ota::usb::valid_authority", "coffee::ota::record::checksum",
              "coffee::ota::record::valid"}
# Direct calls from the single recovery owner. The recovery graph
# must expand every one down to ROM or a checked leaf. No allowance.
REPORT_DRIVERS = {"coffee_boot_warning", "coffee_recover_phase", "coffee_boot_save_error",
                  "coffee_boot_stack_free", "coffee_boot_errno", "nvs_set_blob", "nvs_set_u32",
                  "nvs_set_i32", "nvs_commit"}
SLOT_RECOVERY_DRIVERS = REPORT_DRIVERS | IMAGE_HASH | {"coffee_recover_" + operation for operation in (
    "clock", "stat", "open", "read", "close", "erase", "write",
    "select",
)} | {"coffee_recovery_yield_image"} | NVS_WRITE
IMAGE_DRIVERS = IMAGE_HASH | {"coffee_image_" + operation for operation in (
    "stat", "open", "read", "close",
)} | {"coffee_recovery_yield_image"}
SD_DRIVERS = JOURNAL_READ | JOURNAL_WRITE | IMAGE_DRIVERS | REPORT_DRIVERS | {"coffee_recover_select"} | {
    "coffee_sd_" + operation for operation in (
        "directory", "loaded", "failed", "state", "verified_size", "read",
        "begin", "write", "abort", "end",
    )}
BOARD_DRIVERS = {"coffee_board_" + operation for operation in (
    "bus", "device", "read", "write", "latch", "configure", "released",
)} | REPORT_DRIVERS | {"mount_sd", "coffee_recover_clock"}
BOOT_DRIVERS = {"coffee_boot_" + operation for operation in (
    "console", "delay", "running", "confirm", "partition", "loaded", "failure",
    "flush", "restart",
)} | NVS_READ | {"coffee_panic_record_prepare_boot", "nvs_flash_init"}
RECOVERY_DRIVERS = SLOT_RECOVERY_DRIVERS | SD_DRIVERS | BOARD_DRIVERS | BOOT_DRIVERS
RECOVERY_MOUNT = "coffee::ota::board_adapter::prepare"
RECOVER_SD = "coffee::ota::sd_adapter::execute"
RECOVER_SLOTS = "coffee::ota::usb::recover_adapter::io::slots"
RECOVERY_CALLERS = {RECOVERY_MOUNT: BOARD_DRIVERS,
                    RECOVER_SLOTS: SLOT_RECOVERY_DRIVERS,
                    RECOVER_SD: SD_DRIVERS,
                    "coffee_recovery_run": RECOVERY_DRIVERS}
RECOVERY_ROOTS = OTA_COMMON | RECOVERY_CALLERS.keys()
ROOTS = OTA_COMMON | {
    *START_JOURNAL,
    "coffee_clock_sync_status", "coffee_clock_next", "coffee_clock_synchronized",
    *PRODUCERS, OTA_EXECUTE, OTA_MOUNT,
    "coffee_usb_drain_start", "coffee_usb_drain_read",
    "coffee_data_plane_ota_status",
    "coffee_data_plane_usb_ota_poc_status", "coffee_data_plane_usb_ota_poc_diagnostics",
    "coffee::ota::record::untracked_allowed",
    "coffee::inbox_adapter::activity_locked",
    "coffee_uart_copy_current_stop_input",
    "coffee_uart_request_stop",
    "coffee_telemetry_task",
    "coffee_storage_task", STORAGE_TAKE, STORAGE_DELIVER,
    "coffee_sqlite_vfs_copy_last_error", "coffee_vfs_error",
    "coffee_vfs_claim", "coffee_vfs_release",
    DB_APPLY,
    *DISPLAY_LAYOUT, "coffee::display::mailbox_adapter::snapshot",
    "coffee_layout_parse_begin", "coffee_layout_parse_end",
    "coffee_display_field", "coffee_display_ui_text_valid", "coffee_display_ui_font_name",
    "coffee_display_command", "coffee_display_text_size",
    "coffee_display_task_graph", "coffee_display_link", "coffee::display::compose_adapter::compose", "coffee::display::canvas_adapter::next_command", "coffee::display::canvas_adapter::paint",
    "coffee_display_preview",
    "coffee_data_plane_touch_events", "coffee_data_plane_display_rotation_request",
    "coffee_touch_task",
    "coffee_data_plane_sound_settings_set", "coffee_data_plane_display_sleep_settings_set",
    "coffee_data_plane_display_rotation_initialize",
    "coffee_data_plane_display_profile",
    *DISPLAY_CAPTURE, "coffee::display::capture_adapter::service",
    "coffee_display_graph_clear",
    "coffee_data_plane_display_model", "coffee_data_plane_display_context",
    "coffee::display::projection_adapter::refresh",
    "coffee_display_task",
    "coffee_brew_task",
    "coffee_brew_runtime_revoke", "coffee_brew_runtime_command",
    "coffee_brew_runtime_snapshot", "coffee_brew_runtime_stack_min_free_bytes",
    "coffee_cpu_role", "coffee_cpu_snapshot", "coffee_cpu_release",
    "coffee_machine_boot", "coffee_uart_port_config", "coffee_uart_profile_revision",
    "coffee_data_plane_pump_strength_status", "coffee_data_plane_pump_interface_select",
    "coffee_data_plane_pump_strength_override", "coffee_data_plane_pump_strength_reset",
    "coffee_pump_flow_configure", "coffee_data_plane_pump_flow_shot_fit",
    "coffee_pump_flow_commit",
    "coffee_data_plane_selected_recipe", "coffee_data_plane_live_recipe",
    "coffee_data_plane_snapshot", "coffee_data_plane_stop_learning_completion",
    "coffee_data_plane_display_ui_wake",
    "coffee_thermal_fit_reason_name",
    "coffee::scale::timer_adapter::cycle",
    "coffee_bookoo_timer_command_name",
    "coffee_bookoo_timer_command_state_name",
    "coffee_bookoo_timer_reason_name",
    "coffee_bookoo_timer_state_name",
    "coffee_scale_receive", "coffee_scale_advertisement",
    "coffee::scale::report_adapter::stop_snapshot", "coffee_scale_report",
    "coffee_scale_start", "coffee_scale_timeout",
    "coffee_scale_configure",
    "coffee_scale_scan", "coffee_scale_select",
    "coffee_scale_host_sync", "coffee_scale_host_reset", "coffee_scale_host_exited",
    "coffee_scale_queue_callback",
    "coffee_scale_tare",
    "coffee::control::authority::authorize",
    "coffee::control::authority::complete", "coffee::control::buffer_adapter::decode_plan",
    "coffee::control::buffer_adapter::decode_service",
    "coffee_uart_control_open_native", "coffee_uart_control_publish_native",
    "coffee_uart_control_prepare_plan", "coffee_uart_control_prepare_service",
    "coffee_uart_control_service_native", "coffee_uart_control_inject_native",
    "coffee_uart_control_renew_native", "coffee_uart_control_close_native",
    "coffee_uart_control_status_native", "coffee_uart_control_receipt_native",
    "coffee_uart_control_poll_native",
    "coffee::control::owners::update_water",
    "coffee_ota_watchdog_start", "coffee_watch_task",
    "coffee::ota::watch_adapter::trial_active", "coffee_usb_ota_poc_test_hold_if_requested",
    "coffee_body_task",
    "coffee::boot_adapter::start", "coffee_data_plane_start_error",
    "coffee_data_plane_resource_submit",
    "coffee_vm_call_begin", "coffee_vm_call_complete", "coffee_vm_reply_bytes",
    "coffee_vm_reply_register", "coffee_vm_reply_release",
    "coffee_machine_attach", "coffee_machine_detach",
    "coffee_client_retry",
    "coffee_session_id_valid",
    "coffee_client_snapshot",
    "coffee_command_submit",
    "coffee_command_read",
    DB_START, "coffee_data_plane_storage_failure_diagnostics",
    "coffee_data_plane_shot_submit", "coffee_recipe_profile_submit", DB_QUERY,
    "coffee_data_plane_stop_learning_status",
    "coffee_data_plane_set_target", "coffee_data_plane_set_target_profile",
    "coffee_data_plane_set_steam_target_profile",
    "coffee_data_plane_log_files", "coffee_data_plane_request_log_range",
    "coffee_data_plane_job", "coffee_data_plane_job_payload",
    DB_FIT_BEGIN, DB_FIT_NEXT,
    "coffee_flow_restore", "coffee_flow_set", "coffee_data_plane_flow_debug_capture_status",
    DEBUG_STORE,
    "coffee::transport::capture::history::restore", "coffee_history_settings", "coffee_history_set",
    "coffee_data_plane_status",
    "coffee_data_plane_control_owner_wait", "coffee_data_plane_control_owner_wake",
    "coffee::wake::scale", "coffee::wake::ui",
    "coffee_uart_storage_queue_snapshot",
    "coffee_uart_worker_task",
    "coffee_uart_supervisor_task",
    "coffee_data_plane_machine_events", "coffee_subscription_next",
    "coffee_owner_claim_mask",
    "coffee_builtin_frame_validate", "coffee_builtin_frame_repair", "coffee_builtin_frame_make",
    "coffee_builtin_frame_decode_with_sensor_adc", "coffee_builtin_signal_decode", "coffee_builtin_signal_encode",
    "coffee_panic_record_running",
    "coffee_vm_copy_text", "coffee_vm_timestamp",
    "coffee_release_asset_index", "coffee_release_identity_size",
    "coffee_release_read_size", "coffee_release_seek",
    "coffee_scale_task",
    "coffee::brew::input::startup_prime_safe",
    "coffee_data_plane_pressure_status",
    "coffee_pump_task",
    "coffee::scale::handoff_adapter::push",
}
# All accepted instructions other than control flow, stores and ENTRY either
# write their first operand or leave integer registers unchanged.
WRITES = set("""
add add.n add.s addi addi.n addmi addx2 addx4 addx8 and extui float.s l16ui l16si
l32i l32i.n l32r l8ui lsi max maxu min minu mov.n mov.s movi movi.n
mul.s mul16s mul16u mull mulsh muluh neg ole.s olt.s or rfr sext sll slli src srl srai srli sub sub.s
trunc.s utrunc.s ufloat.s ule.s ult.s un.s wfr xor rsil rsr.prid moveqz neg.s saltu
madd.s msub.s sra movltz oeq.s ueq.s abs.s nsau movnez movf movt movf.s movt.s salt
addexp.s addexpm.s const.s divn.s maddn.s mksadj.s nexp01.s sqrt0.s
div0.s mkdadj.s rsr.ps rer movgez abs quos quou remu rems subx2 subx4 subx8
""".split())
STORES = {"s8i", "s16i", "s32i", "s32i.n", "ssi"}
BRANCHES = set("""
beq beqi beqz beqz.n bf bge bgei bgeu bgeui bgez blt blti bltu bltui bltz
bne bnei bnez bnez.n bt bbc bbs bbci bbsi bnall bany ball bnone loopnez
""".split())
INSTRUCTION = re.compile(r"^\s*([0-9a-f]+):\s+([0-9a-f]{4,6})\s+(\S+)\s*(.*)$")


def decode(disassembly, start, size, frame, *, disassemble_at=None, before=0,
           platform=None):
    code = {}
    pending = [start]
    while pending:
        pc = pending.pop()
        if pc in code:
            continue
        if not start - before <= pc < start + size:
            raise ValueError(f"branch outside body at {pc:#x}")
        # Newlib inserts padding after unconditional transfers. A linear
        # sweep can decode it together with part of the next instruction.
        # Restart objdump at each reachable destination following a gap.
        block = disassembly if pc == start else disassemble_at(pc)
        for line in block.splitlines():
            m = INSTRUCTION.match(line)
            if not m:
                continue
            address, raw, op, args = m.groups()
            if int(address, 16) != pc or len(raw) not in (4, 6):
                raise ValueError(f"discontinuous instructions at {pc:#x}")
            following = pc + len(raw) // 2
            if following > start + size:
                raise ValueError(f"instruction extends outside body at {pc:#x}")
            operands = [arg.strip() for arg in args.split(",")]
            code[pc] = (following, op, operands)
            pc = following
            if disassemble_at:
                if platform and platform.terminal(op, operands, pc == start + size):
                    break
                if op == "jx" and platform:
                    pending.extend(platform.decode_switch(code, int(address, 16)))
                    break
                if op in BRANCHES or op == "j":
                    pending.append(int(operands[-1].split()[0], 16))
                if op in ("j", "retw", "retw.n") or pc in code:
                    break
        else:
            if disassemble_at or pc != start + size:
                raise ValueError(f"missing instructions at {pc:#x}")
    if start not in code:
        raise ValueError(f"missing entry at {start:#x}")
    if disassemble_at:
        end = start - before
        for pc in sorted(code):
            if pc < end:
                raise ValueError(f"overlapping instructions at {pc:#x}")
            end = code[pc][0]
    _, op, args = code[start]
    if (op != "entry" or args[0] != "a1" or int(args[1], 0) != frame
            or frame < 16 or frame % 16):
        raise ValueError(f"ENTRY and unwind frame disagree at {start:#x}")
    return code


def _private_slots(code, frame, platform=None):
    """Exclude the register save area and address-taken locals from spill facts."""
    limit = frame - 16
    branches = {int(args[-1].split()[0], 16) for _, op, args in code.values()
                if op in BRANCHES or op == "j"}
    preceding = {end: (op, args) for end, op, args in code.values()}
    for pc, (_, op, args) in code.items():
        if op in STORES and args[1] == "a1":
            offset = int(args[2], 0)
            width = {"s8i": 1, "s16i": 2}.get(op, 4)
            if offset < 0 or offset + width > frame - 16 or offset % width:
                if platform and platform.incoming_argument(frame, op, args):
                    continue
                raise ValueError(f"invalid stack store at offset {offset} in {frame} B frame")
        if op not in WRITES or "a1" not in args[1:]:
            continue
        if op == "or" and args == ["a1", "a1", "a1"]:
            # Xtensa alignment NOP. The SP is unchanged and no other
            # register receives its value, so this cannot expose a slot.
            continue
        if op in ("l8ui", "l16ui", "l16si", "l32i", "l32i.n", "lsi"):
            continue
        if op in ("addi", "addi.n", "addmi") and args[1] == "a1":
            # Under the ABI, a pointer to a local may access its own object
            # or later bytes, never storage preceding that local.
            limit = min(limit, int(args[2], 0))
        elif op in ("add", "add.n") and args[1] == "a1" and pc not in branches:
            # Offsets above ADDI's range use MOVI followed by ADD.
            prev, src = preceding[pc]
            if prev not in ("movi", "movi.n") or src[0] != args[2]:
                limit = 0
                continue
            limit = min(limit, int(src[1], 0))
        else:
            limit = 0
    return limit


def calls(disassembly, start, size, frame, name, *, disassemble_at=None, before=0,
          platform=None, transient=(), call_sites=None):
    """Prove fixed SP and resolve every reachable call. Keep only must-facts."""
    code = decode(disassembly, start, size, frame, disassemble_at=disassemble_at,
                  before=before, platform=platform)
    private = _private_slots(code, frame, platform)
    if platform:
        platform.check(code)
        if platform.dynamic_bytes or platform.switch:
            # A table destination can also enter a spill calculation
            # between the MOVI and ADD checked by _private_slots.
            private = 0
    loops = {}
    for pc, (begin, op, args) in code.items():
        if op in ("loop", "loopnez"):
            end = int(args[-1].split()[0], 16)
            if begin >= end or end not in code or end in loops:
                raise ValueError(f"invalid hardware loop at {pc:#x}")
            loops[end] = begin
            private = 0
    first = code[start][0]
    pending = deque([first])
    states = {first: {}}
    if platform:
        states[first].update(platform.initial())
        # Incoming stack words live in the caller's frame. Only register
        # arguments describe initial values inside this function.
        states[first].update((k, v) for k, v in platform.inputs.get(start, {}).items()
                             if not k.startswith("stack_arg"))
    callees = set()

    def join(pc, facts):
        if pc not in code or pc == start:
            raise ValueError(f"branch outside body or into ENTRY at {pc:#x}")
        if pc in states:
            previous = states[pc]
            # A single callx8 can implement several branches. Keep the
            # union of known addresses only if every path provided one.
            merged = {}
            for k in previous.keys() & facts.keys():
                old, new = previous[k], facts[k]
                if old == new:
                    merged[k] = old
                elif isinstance(old, frozenset) and isinstance(new, frozenset):
                    merged[k] = old | new
            facts = merged
            if facts == previous:
                return
        states[pc] = facts.copy()
        pending.append(pc)

    while pending:
        pc = pending.popleft()
        facts = states[pc].copy()
        following, op, args = code[pc]
        if pc in loops:
            # At LEND the processor may instead execute LBEG again. Include
            # that edge before the instruction at LEND changes registers.
            join(loops[pc], facts)
        dest = args[0]
        if op in ("retw.n", "retw"):
            if platform:
                platform.on_return(facts)
            continue
        if op == "jx" and platform:
            for case in platform.switch_targets(pc, facts.get(dest)):
                join(case, facts)
            continue
        if op in BRANCHES or op == "j":
            # Only prune a successor for facts proved at every predecessor.
            # Re-visiting a join with weaker facts explores both successors.
            if platform and (taken := platform.fixed_branch(pc, op, args, facts)) is not None:
                join(int(args[-1].split()[0], 16) if taken else following, facts)
                continue
            if platform and (fact := platform.fallthrough_fact(op, args, facts)):
                join(int(args[-1].split()[0], 16), facts)
                join(following, {**facts, fact: True})
                continue
            if platform and (index := platform.guarded_index(op, args, facts)):
                target = int(args[-1].split()[0], 16)
                inside, outside = (target, following) if op == "bgeu" else (following, target)
                join(inside, {**facts, index: "bounded_index"})
                join(outside, facts)
                continue
            nonnull = None
            if platform and op in ("beqz", "beqz.n", "bnez", "bnez.n"):
                value = facts.get(dest)
                if value in ("stack", "nonnull"):
                    nonnull = True
                elif value == frozenset({0}):
                    nonnull = False
                elif isinstance(value, frozenset) and 0 in value:
                    # Preserve the non-null subset on the call arm of
                    # an optional callback, including merged callers.
                    dest_pc = int(args[-1].split()[0], 16)
                    positive, zero = ((dest_pc, following) if op.startswith("bnez")
                                      else (following, dest_pc))
                    join(positive, {**facts, dest: value - {0}})
                    join(zero, {**facts, dest: frozenset([0])})
                    continue
                elif isinstance(value, frozenset) and value and all(
                        0x40000000 <= v < 0x44000000 for v in value):
                    nonnull = True
            if nonnull is None or op.startswith("bnez") == nonnull:
                join(int(args[-1].split()[0], 16), facts)
            if op == "j" or nonnull is not None and op.startswith("bnez") == nonnull:
                continue
        elif op in ("call8", "callx8"):
            target = frozenset([int(dest.split()[0], 16)]) if op == "call8" else facts.get(dest)
            if isinstance(target, frozenset):
                if platform:
                    platform.check_arguments(target, facts, pc)
                # Neither the original statement nor a reprepare may inherit
                # a destructor. Check the fifth CALL8 argument on *every*
                # incoming path to each text/blob bind, including joins.
                if transient and target & transient and facts.get("a14") != "transient":
                    raise ValueError(f"unverified SQLite destructor at {pc:#x}")
                if call_sites is not None:
                    call_sites.setdefault(pc, set()).update(target)
                callees.update(target)
            elif (target == "socket_dispatch" and op == "callx8" and dest == "a8"
                  and hasattr(platform, "socket_dispatch")):
                callees.update(platform.socket_dispatch(pc))
                target = None  # Unknown callbacks provide no return facts.
            else:
                raise ValueError(f"unresolved call at {pc:#x} in {name} (+{pc-start:#x})")
            if platform and platform.terminal(op, args, following == start + size):
                if not target or not target <= platform.noreturn:
                    raise ValueError(f"unproven terminal call at {pc:#x}")
                continue
            # CALL8 rotates eight registers. The caller retains a0 through a7.
            for index in range(8, 16):
                facts.pop(f"a{index}", None)
            if platform and (result := platform.return_value(target)) is not None:
                facts["a10"] = result
        elif op == "or" and args == ["a1", "a1", "a1"]:
            pass  # Three-byte alignment NOP in newlib.
        elif op in WRITES:
            if dest in ("a1", "a0"):
                raise ValueError(f"unexpected SP or return register write at {pc:#x}")
            source = facts.get(args[1]) if len(args) > 1 else None
            indexed_base = facts.get(args[2]) if op == "addx4" else None
            result = platform.compute(op, args, facts) if platform else None
            facts.pop(dest, None)
            if result is not None:
                facts[dest] = result
            elif transient and op in ("movi", "movi.n") and int(args[1], 0) == -1:
                facts[dest] = "transient"
            elif op == "l32r":
                literal = re.search(r"\(([0-9a-f]+)(?: |\))", args[1])
                if literal:
                    facts[dest] = frozenset([int(literal[1], 16)])
            elif op == "mov.n" or (op == "or" and args[1] == args[2]):
                if platform and args[1] == "a1":
                    facts[dest] = "stack"
                elif source is not None:
                    facts[dest] = source
            elif (platform and op in ("addi", "addi.n") and source == "heap_or_null"
                  and 0 < int(args[2], 0) <= 128):
                # On this target neither NULL nor an IDF heap pointer can
                # wrap to zero when adding a small positive field offset.
                facts[dest] = "nonnull"
            elif platform and op in ("addi", "addi.n") and args[1] == "a1":
                facts[dest] = ("local", int(args[2], 0))
            elif platform and op == "addx4":
                if value := platform.indexed(indexed_base):
                    facts[dest] = value
            elif op == "l8ui" and platform:
                if value := platform.load_byte(source, int(args[2], 0)):
                    facts[dest] = value
            elif op in ("l32i", "l32i.n"):
                offset = int(args[2], 0)
                if args[1] == "a1" and offset in facts:
                    facts[dest] = facts[offset]
                elif platform and isinstance(source, frozenset):
                    if addresses := platform.load(source, offset, pc):
                        facts[dest] = addresses
        elif op in STORES:
            if platform:
                platform.on_store(op, args, facts)
            # Register spills use private ABI slots, separate from borrowed
            # buffers and the rotating window save area. A partial overwrite
            # destroys any previous address fact for the whole word.
            if args[1] == "a1":
                slot = int(args[2], 0) & ~3
                facts.pop(slot, None)
                if (op in ("s32i", "s32i.n") and dest in facts and
                        (slot + 4 <= private or platform and platform.private_spill(slot, facts[dest]))):
                    facts[slot] = facts[dest]
        elif platform and op == "ill" and platform.terminal(op, args, False):
            continue
        elif op in ("s32c1i", "rsr.ccount"):
            if dest in ("a1", "a0") or (op == "s32c1i" and args[1] == "a1"):
                raise ValueError(f"invalid register or stack access at {pc:#x}")
            facts.pop(dest, None)
        elif platform and op in ("rsr.intenable", "xsr.intenable"):
            if dest in ("a1", "a0"):
                raise ValueError(f"unexpected interrupt register exchange at {pc:#x}")
            facts.pop(dest, None)
        elif platform and op in ("wsr.intclear", "wsr.intenable"):
            pass
        elif (platform and op == "break" and args == ["1", "15"] and name in {
                "heap_caps_free", "heap_caps_realloc_base", "heap_caps_get_allocated_size",
                "spi_hal_init", "esp_sha_dma"}):
            # IDF invalid-input trap. Include the continuation as well, even
            # when a debugger resumes execution after the breakpoint.
            pass
        elif platform and op in ("movsp", "ssa8b"):
            pass  # Any MOVSP must have been separately proven by platform.check.
        elif op not in ("nop", "nop.n", "ssl", "ssr", "ssai", "ssa8l",
                        "loop", "memw", "rsync", "wsr.ps", "wsr.scompare1"):
            raise ValueError(f"unsupported instruction {op} at {pc:#x}")
        join(following, facts)
    return callees


def peaks(graph, frames, leaves):
    """Remove leaves iteratively. A remaining component has a cycle or unknown edge."""
    depths = leaves.copy()
    remaining = set(graph)
    while remaining:
        ready = {node for node in remaining if graph[node] <= depths.keys()}
        if not ready:
            missing = {target for node in remaining for target in graph[node]
                       if target not in graph and target not in leaves}
            if missing:
                raise ValueError("unresolved stack callees: " +
                                 ", ".join(hex(pc) for pc in sorted(missing)))
            raise ValueError("recursive or unresolved stack path: " +
                             ", ".join(hex(pc) for pc in sorted(remaining)))
        for node in ready:
            depths[node] = frames[node] + max((depths[c] for c in graph[node]), default=0)
        remaining -= ready
    return depths


def peak_path(entry, graph, frames, depths, functions):
    """Explain a failed budget using the same linked frames as peaks()."""
    path = []
    pc = entry
    while pc in graph:
        path.append(f"{functions[pc][1]} ({frames[pc]} B)")
        if not graph[pc]:
            return " -> ".join(path)
        pc = max(graph[pc], key=lambda callee: (depths[callee], callee))
    path.append(f"{ROM_LEAVES[pc][0]} ({depths[pc]} B)")
    return " -> ".join(path)


def callback_depths(graph, frames, depths, dispatch):
    """Maximum bytes still live when entering an external callback.

    The internal peak might instead be in a sibling returning before
    dispatch. Positive fixed frames make peak order a topological order.
    Absence from the result means the entry has no external calls.
    """
    retained = {}
    for node in sorted(graph, key=depths.__getitem__):
        below = [retained[t] for t in graph[node] if t in retained]
        if below or node in dispatch:
            retained[node] = frames[node] + max(below, default=0)
    return retained


def _verify_rom(objdump, rom):
    """Verify veneer, fixed frame and the entire reachable leaf body."""
    if hashlib.sha256(rom.read_bytes()).hexdigest() != ROM_SHA256:
        raise ValueError("unrecognized ESP32-S3 ROM image")

    def read(address, size):
        return subprocess.check_output([
            str(objdump), "-d", "--start-address=%#x" % address,
            "--stop-address=%#x" % (address + size), str(rom)], text=True)

    for veneer, (name, body, frame) in ROM_LEAVES.items():
        jump = [(int(m[1], 16), m[3], m[4]) for line in read(veneer, 6).splitlines()
                if (m := INSTRUCTION.match(line))]
        if (len(jump) != 2 or jump[0][:2] != (veneer, "l32r")
                or not jump[0][2].startswith("a9, ") or f"({body:x} " not in jump[0][2]
                or jump[1] != (veneer + 3, "jx", "a9")):
            raise ValueError(f"unrecognized ROM veneer for {name}")
        # ROM assembly shares tails and uses auxiliary blocks before the
        # symbol (e.g. unaligned memcpy). Permit a bounded decode window on
        # either side. Escaping it, allocating again or calling is an error.
        def block(pc):
            return read(pc, body + 1024 - pc)

        if calls(block(body), body, 1024, frame, name,
                 disassemble_at=block, before=1024):
            raise ValueError(f"non-leaf ROM function {name}")


def check(objdump, elf, symbols, frame_sets, evidence=None, *, recovery=False):
    directory = os.environ.get("ESP_ROM_ELF_DIR")
    if not directory:
        raise ValueError("source the pinned ESP-IDF environment for ESP_ROM_ELF_DIR")
    rom = Path(directory) / "esp32s3_rev0_rom.elf"
    _verify_rom(objdump, rom)
    print("Rust ROM SHA-256:", ROM_SHA256)
    roots = RECOVERY_ROOTS if recovery else ROOTS | DIAGNOSTICS.intersection(name for _, _, name in symbols)
    # During firmware builds also catch any newly linked FFI export. A
    # standalone recheck on an archived ELF can use the recorded root set.
    if archive := os.environ.get("COFFEE_RUST_ARCHIVE"):
        nm = Path(objdump).with_name("xtensa-esp32s3-elf-nm")
        defined = subprocess.check_output(
            [nm, "-g", "--defined-only", archive], text=True)
        exports = set(re.findall(r" T (coffee_\w+)$", defined, re.MULTILINE))
        linked = exports.intersection(name for _, _, name in symbols)
        # A checked Rust helper is a stack entry, not an exported C symbol.
        # Require both sets in the linked image below.
        expected = {name for name in roots if not name.startswith("coffee::")}
        if linked != expected:
            raise ValueError(f"Rust export coverage mismatch: {sorted(linked ^ expected)}")
    # Rust task storage also has demangled symbols. Identify objects by
    # their ELF symbol class, never by the absence of an unwind record.
    nm = Path(objdump).with_name("xtensa-esp32s3-elf-nm")
    listing = subprocess.check_output([nm, "--defined-only", elf], text=True)
    data = {int(a, 16) for a in re.findall(r"^([0-9a-f]+) [bBdDrR] ", listing, re.MULTILINE)}
    functions = {}
    for address, size, name in symbols:
        if address in data and name not in roots:
            continue
        if (name in roots or name.startswith(("coffee::", "<coffee::", "core::", "<core::", "<["))
                or " as core::" in name or " as coffee::" in name):
            if address in functions:
                # The linker can fold equivalent immutable and mutable
                # iterator helpers. Only merge identical instruction ranges
                # with identical (ordinary, no-callback) analysis rules.
                old_size, old_name = functions[address]
                if (size == old_size and " as core::" in old_name
                        and " as core::" in name and not old_name.startswith("<coffee::")
                        and not name.startswith("<coffee::")):
                    continue
                raise ValueError(f"ambiguous Rust symbol at {address:#x}: {old_name}, {name}")
            functions[address] = (size, name)
    missing = roots - {name for _, name in functions.values()}
    if missing:
        raise ValueError("missing Rust entry points: " + ", ".join(sorted(missing)))
    math = {addr: (size, name) for addr, size, name in symbols if name in MATH_HELPERS}
    # The pinned Xtensa library implements sqrtf in hand-written assembly
    # without size or CFI. Require its exact 98-byte, single-frame layout.
    matches = re.findall(r"^([0-9a-f]+) T __ieee754_sqrtf$", listing, re.MULTILINE)
    sqrtf = None
    if not recovery:
        if len(matches) != 1:
            raise ValueError("unrecognized newlib sqrtf symbol")
        sqrtf = int(matches[0], 16)
        math[sqrtf] = (98, "__ieee754_sqrtf")
    approved = RECOVERY_DRIVERS if recovery else DIRECT_IMPORTS
    imports = {a: name for a, _, name in symbols if name in approved}
    transient = {a for a, name in imports.items() if name in ("sqlite3_bind_text", "sqlite3_bind_blob")}
    native = {}
    frames, graph = {}, {}
    pending = deque(functions)
    while pending:
        address = pending.popleft()
        size, name = functions[address]
        values = frame_sets.get(address, set())
        if address == sqrtf and not values:
            values = {16}
        if len(values) != 1:
            raise ValueError(f"missing or ambiguous frame for {name}")
        frames[address] = next(iter(values))
        def disassemble(pc):
            return subprocess.check_output([
                str(objdump), "-d", "--start-address=%#x" % pc,
                "--stop-address=%#x" % (address+size), str(elf)], text=True)

        graph[address] = calls(disassemble(address), address, size, frames[address], name,
                               disassemble_at=disassemble if name in MATH_HELPERS else None,
                               transient=transient)
        native[address] = graph[address].intersection(imports)
        graph[address] -= native[address]
        if address == sqrtf and (frames[address] != 16 or graph[address]):
            raise ValueError("expected a leaf assembly sqrtf with a 16-byte frame")
        for target in graph[address]:
            if target in math and target not in functions:
                functions[target] = math[target]
                pending.append(target)
    depths = peaks(graph, frames, {a: item[2] for a, item in ROM_LEAVES.items()})
    dispatch = {a for a in functions if native[a]}
    retained = callback_depths(graph, frames, depths, dispatch)
    results, external = {}, {}
    violations = []
    for address, (_, name) in sorted(functions.items()):
        targets = [functions[t][1] if t in functions else ROM_LEAVES[t][0]
                   for t in sorted(graph[address])]
        targets.extend(imports[t] for t in sorted(native[address]))
        print(f"Rust {name}: frame={frames[address]} peak={depths[address]} B",
              ", ".join(targets))
        if name in roots:
            results[name] = depths[address]
            if address in retained:
                external[name] = retained[address]
            limit = INTERNAL_CAPS.get(name, MAX_INTERNAL_BYTES)
            if depths[address] > limit:
                violations.append((depths[address] - limit, address, name, limit))
    if violations:
        # Several task entries can share one deep helper. Report the
        # largest deficit so one rebuild can cover every affected caller.
        _, entry, name, limit = max(violations)
        failed = ", ".join(f"{n} (+{delta} B)" for delta, _, n, _ in sorted(violations, reverse=True))
        raise ValueError(f"{name} requires {depths[entry]} B internally, "
                         f"above the {limit} B entry budget\n"
                         + peak_path(entry, graph, frames, depths, functions)
                         + f"\nOver budget: {failed}")
    print(f"Verified {len(results)} Rust entry points, {len(graph)} linked functions")
    print(f"Closed call graphs: {len(results) - len(external)}. "
          f"Entries requiring an external callback bound: {len(external)}.")
    for name, count in sorted(external.items()):
        print(f"{name}: up to {count} B retained across external dispatch")
    if evidence is not None:
        evidence.update({
            "rom_sha256": ROM_SHA256,
            "archive_sha256": hashlib.sha256(Path(archive).read_bytes()).hexdigest()
            if archive else None,
            "entry_peaks_bytes": results,
            "max_internal_bytes": max(results.values()),
            "internal_budget_bytes": MAX_INTERNAL_BYTES,
            "retained_at_callback_bytes": external,
            "rom_leaf_bytes": {hex(a): item[2] for a, item in ROM_LEAVES.items()},
            "functions": {hex(a): {
                "name": name, "frame_bytes": frames[a], "peak_bytes": depths[a],
                "callees": [hex(t) for t in sorted(graph[a])],
                "platform_callees": {hex(t): imports[t] for t in sorted(native[a])},
                "excludes_external_callback": a in dispatch,
            } for a, (_, name) in sorted(functions.items())},
        })
    return results
