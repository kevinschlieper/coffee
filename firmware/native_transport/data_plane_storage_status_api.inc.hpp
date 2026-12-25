// Queue observations never run under the data-plane lock.
extern "C" uint32_t coffee_status_shots() {
    return s_shot_event_queue ? uxQueueMessagesWaiting(s_shot_event_queue) : 0;
}
