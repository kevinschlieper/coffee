#pragma once
// Simulate only the port driver. Rust owns byte parsing,
// reauthorization, forwarding, accounting and command settlement.
static struct {
    const uint8_t *bytes;
    unsigned direction;
    size_t count, read, sent;
    uint64_t clock;
    bool interrupt;
} wire;

// The driver copies the submitted item exactly as a FreeRTOS queue
// would. Let the actual worker drain it and publish the FIFO completion
// before the sender resumes, including across one client exchange.
static coffee_uart_transfer_t queued_command;
static bool command_ready;
static replay_task_t sender;
enum { SEND_BLOCKED = 1 };
static uint32_t delayed_id;
static coffee_command_receipt_t late_reply;
static uint8_t expected_command[COFFEE_BUILTIN_FRAME_LCC_COMMAND_LENGTH];

static void submit_and_wait(void) {
    assert(coffee_command_submit(0, expected_command, sizeof(expected_command), &late_reply)
           == COFFEE_ISSUE_ACCEPTED);
}

static void deliver_command(const coffee_uart_transfer_t *item) {
    assert(!wire.bytes && !command_ready && item->direction == 0);
    assert(item->length == sizeof(expected_command));
    assert(!memcmp(item->bytes, expected_command, item->length));
    queued_command = *item;
    command_ready = true;
    wire.direction = item->direction;
    wire.bytes = item->bytes;
    wire.read = wire.count = item->length;
    wire.sent = 0;
    wire.clock = (uint64_t)esp_timer_get_time();
    replay_step(&workers[0], WIRE_WAIT);
    assert(!command_ready && wire.sent == item->length);
    wire.bytes = NULL;
    assert(coffee_command_drain(0) == COFFEE_ISSUE_WAIT);
    if (send_mode == DELAY_RETURN) {
        delayed_id = item->id;
        assert(!replay_park(&sender, SEND_BLOCKED));
    }
}

void *coffee_uart_select(void *set, uint32_t wait_ms) {
    unsigned direction = set == &groups[0] ? 0 : 1;
    assert(!locked && set == &groups[direction] && groups[direction]);
    if (!wait_ms) return NULL;
    assert(wait_ms == 20);
    if (!command_ready && (!wire.bytes || wire.read == wire.count)) {
        assert(replay_park(&workers[direction], WIRE_WAIT));
    }
    if (command_ready) return &commands[direction];
    return wire.bytes ? &ports[direction] : NULL;
}
uint8_t coffee_uart_receive_event(void *queue, uint8_t *fault) {
    (void)fault;
    assert(!locked && wire.bytes && wire.read < wire.count);
    assert(queue == &ports[0] || queue == &ports[1]);
    return COFFEE_WORKER_IO_DATA;
}
bool coffee_uart_receive_command(void *queue, coffee_uart_transfer_t *transfer) {
    assert(!locked && command_ready && queue == &commands[queued_command.direction]);
    *transfer = queued_command;
    command_ready = false;
    return true;
}

int coffee_uart_read_chunk(unsigned direction, uint8_t *bytes, uint32_t capacity) {
    size_t n = wire.count - wire.read;
    if (!n) return 0;
    assert(direction == wire.direction);
    if (wire.interrupt) {
        if (!wire.read) {
            n = 2;
        } else {
            assert(wire.read == 2 && !wire.sent && !control_held && !locked);
            assert(replay_park(&workers[direction], WIRE_INTERRUPT));
            wire.interrupt = false;
            wire.clock += 200;
        }
    }
    assert(n <= capacity);
    memcpy(bytes, wire.bytes + wire.read, n);
    wire.read += n;
    return (int)n;
}
int coffee_uart_write_chunk(unsigned target, const uint8_t *bytes, uint32_t length) {
    assert(!locked && !control_held && target == 1 - wire.direction && tx_held[target]);
    assert(length && wire.sent + length <= wire.count);
    assert(!memcmp(bytes, wire.bytes + wire.sent, length));
    wire.sent += length;
    wire.clock += 100;
    return (int)length;
}

#ifdef COFFEE_SHOT_REPLAY
uint64_t coffee_uart_worker_time(void) { return wire.clock; }
uint32_t coffee_uart_worker_free(void) { return 1; }
void coffee_uart_wait_tick(void) { abort(); }
extern void coffee_uart_worker_task(void *);
static void run_worker(unsigned port) {
    coffee_uart_worker_task((void *)(uintptr_t)port);
}
#else
static int wire_frame(unsigned direction, uint8_t op, coffee_uart_access_t *access) {
    (void)direction;
    switch (op) {
    case COFFEE_WORKER_IO_ENTER: state_lock(); return 1;
    case COFFEE_WORKER_IO_LEAVE: state_unlock(); return 1;
    case COFFEE_WORKER_IO_BORROW:
        return xSemaphoreTake(control_mutex, portMAX_DELAY);
    case COFFEE_WORKER_IO_RETURN:
        return xSemaphoreGive(control_mutex);
    case COFFEE_WORKER_IO_CLOCK:
        access->time_us = wire.clock;
        return 1;
    default: abort();
    }
}

static int wire_tx(unsigned direction, uint8_t op, const coffee_uart_tx_t *tx,
                   const coffee_control_event_t *event) {
    (void)event;
    switch (op) {
    case COFFEE_WORKER_IO_RUNNING: return generated_command_running();
    case COFFEE_WORKER_IO_TX_TICKS: return (int)tx->ticks;
    case COFFEE_WORKER_IO_TX_ENTER: state_lock(); return 1;
    case COFFEE_WORKER_IO_TX_LEAVE: state_unlock(); return 1;
    case COFFEE_WORKER_IO_TX_STATE: {
        state_lock();
        const int flags = coffee_uart_run_flags_locked();
        state_unlock();
        return flags;
    }
    case COFFEE_WORKER_IO_TX_LOCK:
        return xSemaphoreTake(tx_mutex[tx->target], tx->ticks);
    case COFFEE_WORKER_IO_TX_UNLOCK:
        return xSemaphoreGive(tx_mutex[tx->target]);
    case COFFEE_WORKER_IO_TX_WRITE:
        assert(tx->target == 1 - direction);
        return coffee_uart_write_chunk(tx->target, tx->bytes, tx->length);
    default: abort();
    }
}

static int wire_queue(unsigned direction, uint8_t op, coffee_uart_transfer_t *transfer) {
    (void)direction;
    switch (op) {
    case COFFEE_WORKER_IO_ENTER: state_lock(); return 1;
    case COFFEE_WORKER_IO_LEAVE: state_unlock(); return 1;
    case COFFEE_WORKER_IO_START:
        state_lock();
        const int flags = coffee_uart_run_flags_locked();
        state_unlock();
        return flags;
    case COFFEE_WORKER_IO_RUNNING: return generated_command_running();
    case COFFEE_WORKER_IO_SAMPLE: return 1;
    case COFFEE_WORKER_IO_STOP: {
        state_lock();
        const int flags = coffee_uart_run_flags_locked();
        state_unlock();
        return (flags & COFFEE_WORKER_IO_STOPPING) != 0;
    }
    case COFFEE_WORKER_IO_WAIT: case COFFEE_WORKER_IO_POLL: case COFFEE_WORKER_IO_CANCEL:
        return coffee_test_uart_receive(&groups[direction], &commands[direction], &ports[direction],
            op, transfer, coffee_uart_select, coffee_uart_receive_command, coffee_uart_receive_event);
    case COFFEE_WORKER_IO_READ: {
        int n = coffee_uart_read_chunk(direction, transfer->bytes, sizeof(transfer->bytes));
        if (n > 0) transfer->time_us = wire.clock;
        return n;
    }
    default: abort();
    }
}

static void run_worker(unsigned port) {
    coffee_test_uart_worker(port, wire_queue, wire_frame, wire_tx);
}
#endif
static void run_first_worker(void) { run_worker(0); }
static void run_second_worker(void) { run_worker(1); }

static void transfer_frame(unsigned dir, const uint8_t *bytes, size_t count, uint64_t at,
                           void (*interrupt)(void)) {
    memset(&wire,0,sizeof(wire));
    wire.direction = dir;
    wire.bytes = bytes;
    wire.count = count;
    wire.clock = at;
    wire.interrupt = interrupt != NULL;
    if (interrupt) {
        replay_step(&workers[dir], WIRE_INTERRUPT);
        // Act from the client thread while the worker is in the driver.
        interrupt();
    }
    replay_step(&workers[dir], WIRE_WAIT);
    assert(wire.sent == count && !tx_held[0] && !tx_held[1] && !control_held && !locked);
    wire.bytes = NULL;
}
#ifdef COFFEE_SHOT_REPLAY
void replay_receive(const uint8_t *bytes, size_t length, uint64_t at) {
    transfer_frame(COFFEE_DIR_GICAR_TO_LCC,bytes,length,at,NULL);
}
#endif
