// Queue observations never run under the data-plane lock.
extern "C" uint32_t coffee_status_shots() {
    return s_shot_event_queue ? uxQueueMessagesWaiting(s_shot_event_queue) : 0;
}

extern "C" uint32_t coffee_status_telemetry() {
    auto queue = __atomic_load_n(&s_telemetry_queue, __ATOMIC_ACQUIRE);
    return queue ? uxQueueMessagesWaiting(queue) : 0;
}
