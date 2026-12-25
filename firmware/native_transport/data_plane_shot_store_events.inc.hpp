extern "C" const char *coffee_storage_detail(const coffee_shot_store_t *store) {
    return store->error;
}

#ifndef ESP_PLATFORM
extern "C" bool coffee_storage_deliver(coffee_shot_store_t *, void *, uint64_t *,
    const coffee_shot_event_t *, coffee_shot_loss_t *);

static inline __attribute__((always_inline))
bool deliver_shot(ShotStorage &storage, const coffee_shot_event_t *event) {
    static_assert(sizeof(storage.query) >= COFFEE_SHOT_QUERY_BYTES, "fit arena");
    return coffee_storage_deliver(&storage.db, &storage.query, &storage.retry_at_us,
                                  event, &storage.files.loss_slot());
}
#endif
