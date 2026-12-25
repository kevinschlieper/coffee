#pragma once
// Simulate the port driver and a finite lease. Rust owns byte parsing,
// reauthorization, forwarding, accounting and command settlement.
static struct {
    const uint8_t *bytes;
    size_t count, read, sent;
    bool started, done, control, transmitting;
    uint64_t clock;
    void (*interrupt)(void);
} wire;

static int wire_frame(unsigned direction, uint8_t op, coffee_uart_access_t *access,
                      coffee_control_event_t *event) {
    (void)direction;
    (void)event;
    switch (op) {
    case COFFEE_WORKER_IO_ENTER: state_lock(); return 1;
    case COFFEE_WORKER_IO_LEAVE: state_unlock(); return 1;
    case COFFEE_WORKER_IO_BORROW:
        assert(!wire.control && !locked);
        wire.control = true;
        return 1;
    case COFFEE_WORKER_IO_RETURN:
        assert(wire.control && !locked);
        wire.control = false;
        return 1;
    case COFFEE_WORKER_IO_CLOCK:
        access->time_us = wire.clock;
        return 1;
    default: abort();
    }
}

static int wire_tx(unsigned direction, uint8_t op, const coffee_uart_tx_t *tx,
                   const coffee_control_event_t *event) {
    switch (op) {
    case COFFEE_WORKER_IO_TX_BAUD: return 115200;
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
        assert(!wire.transmitting && !wire.control && !locked);
        wire.transmitting = true;
        return 1;
    case COFFEE_WORKER_IO_TX_UNLOCK:
        assert(wire.transmitting);
        wire.transmitting = false;
        return 1;
    case COFFEE_WORKER_IO_TX_WRITE:
        assert(!locked && !wire.control && wire.transmitting && tx->target == 1 - direction);
        assert(tx->length && wire.sent + tx->length <= wire.count);
        assert(!memcmp(tx->bytes,wire.bytes+wire.sent,tx->length));
        wire.sent += tx->length;
        wire.clock += 100;
        return (int)tx->length;
    case COFFEE_WORKER_IO_TX_RAW:
        coffee_uart_record(direction, tx->origin, tx->bytes, tx->length, tx->count,
            tx->rx_us, tx->end_us, tx->wait_us, tx->measured, tx->enqueued, tx->flags);
        return 1;
    case COFFEE_WORKER_IO_TX_CONTROL:
        coffee_uart_record_control(event,tx->count,tx->end_us,tx->flags);
        return 1;
    default: abort();
    }
}

static int wire_queue(unsigned direction, uint8_t op, coffee_uart_transfer_t *transfer) {
    (void)direction;
    switch (op) {
    case COFFEE_WORKER_IO_ENTER: state_lock(); return 1;
    case COFFEE_WORKER_IO_LEAVE: state_unlock(); return 1;
    case COFFEE_WORKER_IO_TAKE:
        assert(!wire.started || wire.done);
        wire.started = true;
        return !wire.done;
    case COFFEE_WORKER_IO_START:
        state_lock();
        const int flags = coffee_uart_run_flags_locked();
        state_unlock();
        return flags;
    case COFFEE_WORKER_IO_SAMPLE: return 1;
    case COFFEE_WORKER_IO_STOP: return wire.read == wire.count;
    case COFFEE_WORKER_IO_WAIT: return COFFEE_WORKER_IO_DATA;
    case COFFEE_WORKER_IO_POLL: return COFFEE_WORKER_IO_IDLE;
    case COFFEE_WORKER_IO_STEAM:
#ifdef COFFEE_SHOT_REPLAY
        return coffee_data_plane_steam_water_ready();
#else
        return 0;
#endif
    case COFFEE_WORKER_IO_READ: {
        size_t n = wire.count - wire.read;
        if (wire.interrupt) {
            if (!wire.read) {
                n = 2;
            } else {
                assert(wire.read == 2 && !wire.sent && !wire.control && !locked);
                wire.interrupt();
                wire.clock += 200;
            }
        }
        assert(n && n <= sizeof(transfer->bytes));
        transfer->time_us = wire.clock;
        memcpy(transfer->bytes, wire.bytes + wire.read, n);
        wire.read += n;
        return (int)n;
    }
    case COFFEE_WORKER_IO_FINISH: wire.done = true; return 1;
    default: abort();
    }
}

static void transfer_frame(unsigned dir, const uint8_t *bytes, size_t count, uint64_t at,
                           void (*interrupt)(void)) {
    memset(&wire,0,sizeof(wire));
    wire.bytes = bytes;
    wire.count = count;
    wire.clock = at;
    wire.interrupt = interrupt;
    coffee_test_uart_worker(dir,wire_queue,wire_frame,wire_tx);
    assert(wire.done && wire.sent == count && !wire.transmitting && !wire.control && !locked);
    wire.bytes = NULL;
}
#ifdef COFFEE_SHOT_REPLAY
void replay_receive(const uint8_t *bytes, size_t length, uint64_t at) {
    transfer_frame(COFFEE_DIR_GICAR_TO_LCC,bytes,length,at,NULL);
}
#endif
