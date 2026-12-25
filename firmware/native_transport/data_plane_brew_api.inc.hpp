extern "C" void coffee_brew_enter(void) { portENTER_CRITICAL(&s_lock); }
extern "C" void coffee_brew_leave(void) { portEXIT_CRITICAL(&s_lock); }

extern "C" void *coffee_capture_allocate(size_t bytes) {
    return heap_caps_calloc(1, bytes, MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
}

extern "C" void coffee_capture_free(void *pool) { heap_caps_free(pool); }
