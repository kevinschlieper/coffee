// The production Rust supervisor runs to its normal event wait. Only
// one thread at a time can advance between rendezvous. An injected owner
// event makes the supervisor join both leases and rebuild the pair.
enum owner_phase { OWNER_ADVANCE, OWNER_RUNNING, OWNER_RETRY, OWNER_EXIT };
static pthread_t supervisor_thread;
static pthread_cond_t ready = PTHREAD_COND_INITIALIZER;
static pthread_mutex_t schedule = PTHREAD_MUTEX_INITIALIZER;
static enum owner_phase owner_phase;

static void owner_wait(enum owner_phase target) {
    assert(!pthread_mutex_lock(&schedule));
    owner_phase = target == OWNER_EXIT ? OWNER_EXIT : OWNER_ADVANCE;
    assert(!pthread_cond_signal(&ready));
    while (owner_phase != target)
        assert(!pthread_cond_wait(&ready, &schedule));
    assert(!pthread_mutex_unlock(&schedule));
}

static bool suspend_owner(enum owner_phase state) {
    assert(!pthread_mutex_lock(&schedule));
    if (owner_phase != OWNER_EXIT) {
        owner_phase = state;
        assert(!pthread_cond_signal(&ready));
        while (owner_phase == state)
            assert(!pthread_cond_wait(&ready, &schedule));
    }
    const bool resume = owner_phase != OWNER_EXIT;
    assert(!pthread_mutex_unlock(&schedule));
    return resume;
}

int coffee_uart_supervisor_io(uint8_t op, unsigned port, uint32_t ms) {
    assert(port < 2 && !locked);
    switch (op) {
    case COFFEE_PAIR_RESET:
        assert(reset_run_counters());
        break;
    case COFFEE_PAIR_ALLOC_COMMANDS:
        assert(!coffee_uart.command_queues[port]);
        coffee_uart.command_queues[port] = &core;
        break;
    case COFFEE_PAIR_FREE_COMMANDS:
        coffee_uart.command_queues[port] = NULL;
        break;
    case COFFEE_PAIR_ALLOC_SET:
        assert(!coffee_uart.worker_queue_sets[port]);
        coffee_uart.worker_queue_sets[port] = &core;
        break;
    case COFFEE_PAIR_FREE_SET:
        coffee_uart.worker_queue_sets[port] = NULL;
        break;
    case COFFEE_PAIR_TAKE_EVENT:
        return -1;
    case COFFEE_PAIR_DRAIN_STATE:
        return COFFEE_ISSUE_DONE;
    case COFFEE_PAIR_COMMIT:
        assert(coffee_uart_commit_run());
        break;
    case COFFEE_PAIR_WAIT_OWNER:
        return suspend_owner(OWNER_RUNNING);
    case COFFEE_PAIR_FAULT_CODE: {
        state_lock();
        const int fault = coffee_uart_run_fault_locked();
        state_unlock();
        return fault;
    }
    case COFFEE_PAIR_STOP_WORKERS:
        coffee_uart_stop_workers(0);
        break;
    case COFFEE_PAIR_WAIT_RETRY:
        assert(ms && !coffee_uart.command_queues[0] && !coffee_uart.command_queues[1]);
        return suspend_owner(OWNER_RETRY);
    case COFFEE_PAIR_RETRY_CLEANUP:
        abort();
    default:
        // Driver setup, both task leases and empty queue operations succeed.
        break;
    }
    return 0;
}

static void *run_supervisor(void *arg) {
    coffee_uart_supervisor_task(arg);
    return NULL;
}

static void start_supervisor(void) {
    assert(!pthread_mutex_lock(&schedule));
    assert(!pthread_create(&supervisor_thread, NULL, run_supervisor, NULL));
    while (owner_phase != OWNER_RUNNING)
        assert(!pthread_cond_wait(&ready, &schedule));
    assert(!pthread_mutex_unlock(&schedule));
}

void replay_supervisor_end(void) {
    owner_wait(OWNER_EXIT);
    assert(!pthread_join(supervisor_thread, NULL));
    coffee_lifecycle_t last;
    state_lock();
    coffee_uart_lifecycle_locked(&last);
    state_unlock();
    assert(!last.installed_mask && !last.worker_mask);
}
