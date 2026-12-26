extern "C" int coffee_shot_store_apply_event(
    coffee_shot_store_t *store, const coffee_shot_event_t *event) {
    if (store == nullptr || !store->ready || event == nullptr) return SQLITE_MISUSE;
    return coffee_db_apply(storage_task_id(), store, event, nullptr);
}

extern "C" int coffee_shot_store_apply_loss(
    coffee_shot_store_t *store, const coffee_shot_loss_t *loss) {
    if (store == nullptr || !store->ready || loss == nullptr) return SQLITE_MISUSE;
    return coffee_db_apply(storage_task_id(), store, nullptr, loss);
}

// Host-only timing probes for the actual insert calls.
extern "C" void coffee_sql_reset_timing() {
#if defined(COFFEE_SHOT_STORE_TESTING)
    s_test_insert_timing_hook = nullptr;
    s_test_insert_timing_context = nullptr;
#endif
}
extern "C" uint64_t coffee_sql_timing_begin(uint8_t) {
#if defined(COFFEE_SHOT_STORE_TESTING)
    if (s_test_insert_timing_hook != nullptr) {
        timespec now = {};
        clock_gettime(CLOCK_MONOTONIC, &now);
        return static_cast<uint64_t>(now.tv_sec) * 1000000000U + now.tv_nsec;
    }
#endif
    return 0;
}
extern "C" void coffee_sql_timing_end(uint8_t kind, uint64_t before) {
#if defined(COFFEE_SHOT_STORE_TESTING)
    if (before && s_test_insert_timing_hook != nullptr) {
        const uint64_t after = coffee_sql_timing_begin(kind);
        s_test_insert_timing_hook(s_test_insert_timing_context,
            static_cast<coffee_shot_store_test_insert_kind_t>(kind),
            after > before ? after - before : 0);
    }
#else
    (void)kind;
    (void)before;
#endif
}
