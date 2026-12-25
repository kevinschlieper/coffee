// Queue lock and dormant controller for the production sensor inbox.
static bool sensor_lock;
void coffee_slot_lock(bool enter) {
    assert(!held && sensor_lock != enter);
    sensor_lock = enter;
}
uint8_t coffee_wake_phase(void) { assert(!held && !sensor_lock); return 0; }
void coffee_wake_give(void *handle) { (void)handle; assert(false); }
void coffee_wake_take(void *handle, int32_t timeout) { (void)handle; (void)timeout; assert(false); }
