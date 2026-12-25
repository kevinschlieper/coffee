// Queue lock and dormant controller for the production sensor inbox.
static bool sensor_lock;
void coffee_slot_lock(bool enter) {
    assert(!held && sensor_lock != enter);
    sensor_lock = enter;
}
uint8_t coffee_wake_phase(void) { assert(!held && !sensor_lock); return 0; }
bool coffee_wake_ready(void) { return false; }
void coffee_wake_give(void) { assert(false); }
void coffee_wake_take(int32_t timeout) { (void)timeout; assert(false); }
