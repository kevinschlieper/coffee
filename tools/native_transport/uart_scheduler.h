// An injected owner event makes the supervisor join both leases and
// rebuild the pair. Park only at the two normal supervisor waits.
#include "replay_task.h"
enum owner_phase { OWNER_RUNNING = 1, OWNER_RETRY };
static unsigned granted, started;
static bool cancel_grant;
static replay_task_t supervisor;

bool coffee_uart_pending_rx(unsigned port, uint32_t *out) {
    assert(port < 2 && !locked);
    *out = 0;
    return true;
}
bool coffee_uart_pop_command(unsigned port, uint32_t *out) {
    (void)out;
    assert(port < 2 && !locked);
    return false;
}

int coffee_uart_supervisor_io(uint8_t op, unsigned port, uint32_t ms) {
    assert(port < 2 && !locked);
    switch (op) {
    case COFFEE_PAIR_RESET:
#ifndef COFFEE_SHOT_REPLAY
        if (!coffee_uart_reset_run()) return COFFEE_ERR_BUSY;
#endif
        break;
    case COFFEE_PAIR_GRANT_WORKER:
        ++granted;
        if (cancel_grant && granted == 2) {
            cancel_grant = false;
            coffee_uart_stop_workers(0);
        }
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
    case COFFEE_PAIR_COMMIT:
#ifndef COFFEE_SHOT_REPLAY
        if (!coffee_uart_commit_run()) return COFFEE_ERR_BUSY;
#endif
        ++started;
        break;
    case COFFEE_PAIR_WAIT_OWNER:
        return replay_park(&supervisor, OWNER_RUNNING);
#ifndef COFFEE_SHOT_REPLAY
    case COFFEE_PAIR_FAULT_CODE: {
        state_lock();
        const int fault = coffee_uart_run_fault_locked();
        state_unlock();
        return fault;
    }
    case COFFEE_PAIR_STOP_WORKERS:
        coffee_uart_stop_workers(0);
        break;
#endif
    case COFFEE_PAIR_WAIT_RETRY:
        assert(ms && !coffee_uart.command_queues[0] && !coffee_uart.command_queues[1]);
        return replay_park(&supervisor, OWNER_RETRY);
    case COFFEE_PAIR_RETRY_CLEANUP:
        abort();
    default:
        // Driver setup, both task leases and empty queue operations succeed.
        break;
    }
    return 0;
}

static void run_supervisor(void) {
    coffee_uart_supervisor_task(NULL);
}

void replay_supervisor_end(void) {
    replay_stop(&supervisor);
    coffee_lifecycle_t last;
    state_lock();
    coffee_uart_lifecycle_locked(&last);
    state_unlock();
    assert(!last.installed_mask && !last.worker_mask);
}
