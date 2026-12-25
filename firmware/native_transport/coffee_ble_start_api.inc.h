// Platform resources. The Rust launch owner retains both backing arrays
// and withdraws the borrowed handles before freeing either queue.
void coffee_scale_heap(uint8_t kind, coffee_radio_heap_t *out) {
    uint32_t caps = MALLOC_CAP_8BIT |
        (kind == 1 ? MALLOC_CAP_SPIRAM : MALLOC_CAP_INTERNAL);
    if (kind == 2) caps |= MALLOC_CAP_DMA;
    out->free_bytes = heap_caps_get_free_size(caps);
    out->largest = heap_caps_get_largest_free_block(caps);
}

#include "coffee_ble_queues.inc.h"

int32_t coffee_scale_timer_create(void **out) {
    const esp_timer_create_args_t args = {
        .callback = startup_deadline_callback,
        .dispatch_method = ESP_TIMER_TASK,
        .name = "scale_start_deadline",
    };
    esp_timer_handle_t timer = NULL;
    esp_err_t error = esp_timer_create(&args, &timer);
    *out = timer;
    return error;
}

int32_t coffee_scale_timer_arm(void *timer, uint64_t remaining) {
    return esp_timer_start_once(timer, remaining);
}

void coffee_scale_timer_stop(void *timer) {
    (void)esp_timer_stop(timer);
}

void coffee_scale_record_initial(uint64_t at_us, const ble_addr_t *peer) {
    coffee_submit_scale_quality(COFFEE_SHOT_SCALE_REASON_DEVICE_SELECTION,
        at_us, 0, 0, peer->type, peer->val, 0, 0);
}

bool coffee_scale_launch_manager(void) {
    TaskHandle_t task = NULL;
    BaseType_t result = xTaskCreateWithCaps(coffee_scale_task,
        COFFEE_BLE_MANAGER_TASK_NAME, COFFEE_BLE_MANAGER_STACK_BYTES,
        (void *)&scale_driver, COFFEE_BLE_MANAGER_PRIORITY, &task,
        MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
    if (result == pdPASS) {
        portENTER_CRITICAL(&owner_mux);
        manager_task_handle = task;
        portEXIT_CRITICAL(&owner_mux);
    }
    return result == pdPASS;
}

static mp_obj_t coffee_ble_start(void) {
    coffee_scale_start(ESP_ERR_NO_MEM);
    return status_object();
}
