extern "C" uint32_t coffee_event_space(QueueHandle_t queue) {
    return uxQueueSpacesAvailable(queue);
}

extern "C" bool coffee_event_send(QueueHandle_t queue, const coffee_shot_event_t *event, uint32_t *depth) {
    if (xQueueSend(queue, event, 0) != pdTRUE) return false;
    *depth = uxQueueMessagesWaiting(queue);
    return true;
}

#ifndef ESP_PLATFORM
extern "C" uint32_t coffee_event_lost(const coffee_shot_event_t *);
extern "C" bool coffee_loss_snapshot(coffee_shot_loss_t *);
extern "C" bool coffee_loss_ack(uint32_t, uint32_t);
extern "C" bool coffee_event_emit(coffee_shot_event_t *);
extern "C" void coffee_event_reset();
#endif
