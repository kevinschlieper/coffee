#pragma once
// Simulate only the port driver. Rust owns byte parsing,
// reauthorization, forwarding, accounting and command settlement.
static struct {
    const uint8_t *bytes;
    size_t count, read, sent;
    uint64_t clock;
    bool interrupt;
} wire;

static int wire_frame(unsigned direction, uint8_t op, coffee_uart_access_t *access) {
    (void)direction;
    switch (op) {
    case COFFEE_WORKER_IO_ENTER: state_lock(); return 1;
    case COFFEE_WORKER_IO_LEAVE: state_unlock(); return 1;
#ifndef COFFEE_SHOT_REPLAY
    case COFFEE_WORKER_IO_BORROW:
        return xSemaphoreTake(control_mutex, portMAX_DELAY);
    case COFFEE_WORKER_IO_RETURN:
        return xSemaphoreGive(control_mutex);
#endif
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
    case COFFEE_WORKER_IO_TX_TICKS: return (int)tx->ticks;
    case COFFEE_WORKER_IO_TX_ENTER: state_lock(); return 1;
    case COFFEE_WORKER_IO_TX_LEAVE: state_unlock(); return 1;
    case COFFEE_WORKER_IO_TX_STATE: {
        state_lock();
        const int flags = coffee_uart_run_flags_locked();
        state_unlock();
        return flags;
    }
#ifndef COFFEE_SHOT_REPLAY
    case COFFEE_WORKER_IO_TX_LOCK:
        return xSemaphoreTake(tx_mutex[tx->target], tx->ticks);
    case COFFEE_WORKER_IO_TX_UNLOCK:
        return xSemaphoreGive(tx_mutex[tx->target]);
#endif
    case COFFEE_WORKER_IO_TX_WRITE:
        assert(!locked && !control_held && tx->target == 1 - direction && tx_held[tx->target]);
        assert(tx->length && wire.sent + tx->length <= wire.count);
        assert(!memcmp(tx->bytes,wire.bytes+wire.sent,tx->length));
        wire.sent += tx->length;
        wire.clock += 100;
        return (int)tx->length;
    default: abort();
    }
}

#ifdef COFFEE_SHOT_REPLAY
void *coffee_uart_select(void *set, uint32_t wait_ms) {
    unsigned direction = set == &groups[0] ? 0 : 1;
    assert(!locked && set == &groups[direction] && groups[direction]);
    if (!wait_ms) return NULL;
    assert(wait_ms == 20);
    if (!wire.bytes || wire.read == wire.count) {
        assert(replay_park(&workers[direction], WIRE_WAIT));
    }
    return wire.bytes ? &ports[direction] : NULL;
}
uint8_t coffee_uart_receive_event(void *queue, uint8_t *fault) {
    (void)fault;
    assert(!locked && wire.bytes && wire.read < wire.count);
    assert(queue == &ports[0] || queue == &ports[1]);
    return COFFEE_WORKER_IO_DATA;
}
bool coffee_uart_receive_command(void *queue, coffee_uart_transfer_t *transfer) {
    (void)queue; (void)transfer;
    abort();
}
#endif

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
    case COFFEE_WORKER_IO_SAMPLE: return 1;
    case COFFEE_WORKER_IO_STOP: {
        state_lock();
        const int flags = coffee_uart_run_flags_locked();
        state_unlock();
        return (flags & COFFEE_WORKER_IO_STOPPING) != 0;
    }
#ifndef COFFEE_SHOT_REPLAY
    case COFFEE_WORKER_IO_WAIT:
        if (!wire.bytes || wire.read == wire.count) {
            assert(replay_park(&workers[direction], WIRE_WAIT));
        }
        return wire.bytes ? COFFEE_WORKER_IO_DATA : COFFEE_WORKER_IO_IDLE;
    case COFFEE_WORKER_IO_POLL: return COFFEE_WORKER_IO_IDLE;
#endif
    case COFFEE_WORKER_IO_READ: {
        size_t n = wire.count - wire.read;
        if (!n) return 0;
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
        assert(n && n <= sizeof(transfer->bytes));
        transfer->time_us = wire.clock;
        memcpy(transfer->bytes, wire.bytes + wire.read, n);
        wire.read += n;
        return (int)n;
    }
    default: abort();
    }
}

static void run_first_worker(void) {
    coffee_test_uart_worker(0, wire_queue, wire_frame, wire_tx);
}
static void run_second_worker(void) {
    coffee_test_uart_worker(1, wire_queue, wire_frame, wire_tx);
}

static void transfer_frame(unsigned dir, const uint8_t *bytes, size_t count, uint64_t at,
                           void (*interrupt)(void)) {
    memset(&wire,0,sizeof(wire));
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
