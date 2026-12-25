// Queue observations never run under the data-plane lock.
extern "C" uint32_t coffee_status_shots(QueueHandle_t queue) {
    return uxQueueMessagesWaiting(queue);
}
