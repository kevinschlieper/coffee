// An injected owner event makes the supervisor join both leases and
// rebuild the pair. Park only at the two normal supervisor waits.
#include "replay_task.h"
enum owner_phase { OWNER_RUNNING = 1, OWNER_RETRY };
static unsigned granted, started;
static bool cancel_grant;
static replay_task_t supervisor;

// Run the two production workers from creation until the supervisor
// joins its final lease. Only one simulated task runs between waits.
enum wire_phase { LEASE_WAIT = 1, WIRE_WAIT, WIRE_INTERRUPT };
static replay_task_t workers[2];
static void run_first_worker(void);
static void run_second_worker(void);
static bool gates[4];
static unsigned allocated, joins;
void *coffee_uart_binary(void) {
    assert(!locked && allocated < 4);
    return &gates[allocated++];
}
void coffee_uart_drop_binary(void *gate) { (void)gate; abort(); }
bool idf_create_worker(unsigned port) {
    assert(!locked && port < 2 && allocated == 2 * port + 2);
    // Preempt the supervisor before task creation returns.
    replay_start(&workers[port], port ? run_second_worker : run_first_worker, LEASE_WAIT);
    return true;
}
bool coffee_uart_give(void *handle) {
    bool *gate = handle;
    assert(!locked && gate >= gates && gate < gates + allocated && !*gate);
    *gate = true;
    if ((gate - gates) % 2 == 0) {
        ++granted;
        if (cancel_grant && granted == 2) {
            cancel_grant = false;
            coffee_uart_stop_workers(0);
        }
    }
    return true;
}
bool coffee_uart_take(void *handle, uint32_t ms) {
    bool *gate = handle;
    assert(!locked && gate >= gates && gate < gates + allocated);
    replay_task_t *task = &workers[(gate - gates) / 2];
    if ((gate - gates) % 2 == 0) {
        assert(ms == UINT32_MAX);
        if (!*gate && !replay_park(task, LEASE_WAIT)) return false;
    } else {
        assert(ms == 2500 && !*gate);
        // Deliver the stop even if this direction never saw any bytes.
        replay_step(task, LEASE_WAIT);
        ++joins;
    }
    assert(*gate);
    *gate = false;
    return true;
}

// Only replace the event group. Rust chooses the bits and whether they
// are consumed. A replay step supplies the asynchronous owner fault.
static uint32_t latched;
void coffee_uart_set_bits(void *events, uint32_t bits) {
    assert(!locked && events == &boot_events);
    if (bits == 1) {
        // Forwarding commits before any client attaches.
        state_lock();
        assert(coffee_uart_run_active_locked() && !latched);
        state_unlock();
        ++started;
    } else {
        assert(!active_run());
        if (bits == 4) {
            assert(launches);
            ++owner_stops;
        } else {
            assert(bits == 2 || bits == 10);
            if (bits & 8) ++wake_stops;
        }
    }
    latched |= bits;
}

#ifdef COFFEE_SHOT_REPLAY
void coffee_uart_clear_bits(void *events, uint32_t bits) {
    assert(!locked && events == &boot_events && bits == 15);
    latched &= ~bits;
}
uint32_t coffee_uart_wait_bits(void *events, uint32_t mask, bool clear) {
    assert(!locked && events == &boot_events);
    if (mask == 3) {
        assert(!clear && (latched & mask));
        return latched;
    }
    assert(clear && mask == 12 && (latched & 1));
    if (replay_park(&supervisor, OWNER_RUNNING)) latched |= 8;
    const uint32_t observed = latched;
    latched &= ~mask;
    return observed;
}
#endif

bool coffee_uart_pending_rx(unsigned port, uint32_t *out) {
    assert(port < 2 && !locked);
    *out = 0;
    return true;
}
bool coffee_uart_pop_command(void *queue, uint32_t *out) {
    (void)out;
    assert(!locked && (queue == &commands[0] || queue == &commands[1]));
    return false;
}

int uart_port_io(uint8_t op, unsigned port, void *member, void *group,
                 void **output, void *event) {
    assert(!locked && port < 2 && !*output);
    switch (op) {
    case COFFEE_PAIR_ALLOC_COMMANDS:
        assert(!commands[port]);
        commands[port] = true;
        *output = &commands[port];
        break;
    case COFFEE_PAIR_ALLOC_SET:
        assert(!groups[port]);
        groups[port] = true;
        *output = &groups[port];
        break;
    case COFFEE_PAIR_INSTALL_DRIVER:
        assert(!ports[port]);
        ports[port] = true;
        *output = &ports[port];
        break;
    case COFFEE_PAIR_ADD_EVENTS: case COFFEE_PAIR_REMOVE_EVENTS:
        assert(member == &ports[port] && group == &groups[port]);
        break;
    case COFFEE_PAIR_ADD_COMMANDS: case COFFEE_PAIR_REMOVE_COMMANDS:
        assert(member == &commands[port] && group == &groups[port]);
        break;
    case COFFEE_PAIR_TAKE_EVENT:
        assert(member == &ports[port] && event);
        return -1;
    case COFFEE_PAIR_FREE_SET:
        assert(member == &groups[port] && groups[port]);
        groups[port] = false;
        break;
    case COFFEE_PAIR_FREE_COMMANDS:
        assert(!group && member == &commands[port] && commands[port]);
        commands[port] = false;
        break;
    case COFFEE_PAIR_DELETE_DRIVER:
        assert(!group && !commands[port] && ports[port]);
        ports[port] = false;
        break;
    default: break;
    }
    return 0;
}

int coffee_uart_supervisor_io(uint8_t op, unsigned port, uint32_t ms) {
    assert(port < 2 && !locked);
    switch (op) {
#ifndef COFFEE_SHOT_REPLAY
    case COFFEE_PAIR_RESET:
        if (!coffee_uart_reset_run()) return COFFEE_ERR_BUSY;
        latched = 0;
        break;
#endif
#ifndef COFFEE_SHOT_REPLAY
    case COFFEE_PAIR_COMMIT:
        if (!coffee_uart_commit_run()) return COFFEE_ERR_BUSY;
        ++started;
        break;
    case COFFEE_PAIR_WAIT_OWNER:
        return replay_park(&supervisor, OWNER_RUNNING);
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
        assert(ms && !commands[0] && !commands[1] && !ports[0] && !ports[1]);
        return replay_park(&supervisor, OWNER_RETRY);
    case COFFEE_PAIR_RETRY_CLEANUP:
        abort();
    default:
#ifndef COFFEE_SHOT_REPLAY
        assert(op == COFFEE_PAIR_DRAIN_PORT);
#else
        abort();
#endif
        break;
    }
    return 0;
}

static void run_supervisor(void) {
    coffee_uart_supervisor_task(NULL);
}

void replay_supervisor_end(void) {
    replay_stop(&supervisor);
    assert(joins == granted && allocated == 4);
    for (unsigned port = 0; port < 2; ++port) replay_stop(&workers[port]);
    coffee_lifecycle_t last;
    state_lock();
    coffee_uart_lifecycle_locked(&last);
    state_unlock();
    assert(!last.installed_mask && !last.worker_mask);
}
