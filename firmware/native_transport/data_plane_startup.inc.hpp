// The Rust owner selects an allocation and retains its token. Only item
// arrays and Rust task workspaces use PSRAM. FreeRTOS can access the control blocks with the flash
// cache disabled, so they live in internal RAM for the entire boot.
DRAM_ATTR StaticQueue_t telemetry_control = {};
DRAM_ATTR StaticQueue_t event_control = {};
DRAM_ATTR StaticQueue_t job_control = {};

extern "C" void *coffee_start_reserve(uint8_t kind, void *input, size_t bytes) {
    constexpr auto caps = MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT;
    auto *items = static_cast<uint8_t *>(input);
    switch (kind) {
    case COFFEE_BOOT_CAPTURE_ITEMS:
        return heap_caps_malloc(kCaptureQueueDepth * bytes, caps);
    case COFFEE_BOOT_CAPTURES:
        return xQueueCreateStatic(kCaptureQueueDepth, bytes,
                                  items, &telemetry_control);
    case COFFEE_BOOT_EVENT_ITEMS:
        return heap_caps_malloc(kShotEventQueueDepth * bytes, caps);
    case COFFEE_BOOT_EVENTS:
        return xQueueCreateStatic(kShotEventQueueDepth, bytes,
                                  items, &event_control);
    case COFFEE_BOOT_JOB_ITEMS:
        return heap_caps_malloc(kShotJobQueueDepth * bytes, caps);
    case COFFEE_BOOT_JOBS:
        return xQueueCreateStatic(kShotJobQueueDepth, bytes,
                                  items, &job_control);
    case COFFEE_BOOT_LOGS:
        return xQueueCreate(kLogRequestQueueDepth, bytes);
    case COFFEE_BOOT_OTA:
        return xQueueCreate(kOtaQueueDepth, bytes);
    case COFFEE_BOOT_JSON:
        return heap_caps_malloc(bytes, caps);
    case COFFEE_BOOT_SHOTS:
    case COFFEE_BOOT_BREW:
    case COFFEE_BOOT_TELEMETRY:
        return heap_caps_calloc(1, bytes, caps);
    default:
        return nullptr;
    }
}

extern "C" void coffee_start_release(uint8_t kind, void *token) {
    switch (kind) {
    case COFFEE_BOOT_CAPTURE_ITEMS:
    case COFFEE_BOOT_EVENT_ITEMS:
    case COFFEE_BOOT_JOB_ITEMS:
        heap_caps_free(token);
        break;
    case COFFEE_BOOT_CAPTURES:
    case COFFEE_BOOT_EVENTS:
    case COFFEE_BOOT_JOBS:
    case COFFEE_BOOT_LOGS:
    case COFFEE_BOOT_OTA:
        vQueueDelete(static_cast<QueueHandle_t>(token));
        break;
    case COFFEE_BOOT_SHOTS:
    case COFFEE_BOOT_JSON:
    case COFFEE_BOOT_BREW:
    case COFFEE_BOOT_TELEMETRY:
        heap_caps_free(token);
        break;
    }
}
