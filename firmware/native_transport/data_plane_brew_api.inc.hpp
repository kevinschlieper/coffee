extern "C" void coffee_brew_enter(void) { portENTER_CRITICAL(&s_lock); }
extern "C" void coffee_brew_leave(void) { portEXIT_CRITICAL(&s_lock); }

extern "C" void *coffee_capture_allocate(size_t bytes) {
    return heap_caps_calloc(1, bytes, MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
}

extern "C" void coffee_capture_free(void *pool) { heap_caps_free(pool); }


extern "C" void coffee_data_plane_brew_request_snapshot(
    coffee_brew_request_snapshot_t *request) {
    portENTER_CRITICAL(&s_lock);
    coffee_request_locked(request);
    portEXIT_CRITICAL(&s_lock);
}

extern "C" bool coffee_data_plane_brew_runtime_snapshot(
    coffee_brew_runtime_snapshot_t *snapshot) {
    if (snapshot == nullptr) return false;
    memset(snapshot, 0, sizeof(*snapshot));
    portENTER_CRITICAL(&s_lock);
    coffee_brew_snapshot_locked(snapshot);
    portEXIT_CRITICAL(&s_lock);
    return true;
}
