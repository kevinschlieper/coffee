// Exercise the real VM handoff and cleanup with the scheduler stopped
// precisely between native completion and reacquiring the GIL.
#include "coffee_vm.h"
#include "client_commands.h"
#include <assert.h>
#include <setjmp.h>
#include <stdlib.h>

typedef uintptr_t mp_obj_t;
typedef uint32_t TickType_t;
typedef struct { jmp_buf frame; void *ret_val; } nlr_buf_t;
static jmp_buf caught;
static nlr_buf_t *active;
static unsigned allocations, detaches, waits;
static uint64_t now;
static bool finish_on_wait;
static bool gil = true, boxing_fails, reset;
static coffee_brew_command_result_t result;
#define nlr_push(p) (active = (p), setjmp((p)->frame))
#define nlr_pop() (active = NULL)
#define nlr_jump(x) longjmp(caught, 1)
#define mp_raise_ValueError(...) longjmp(caught, 4)
#define mp_raise_msg(...) longjmp(caught, 2)
#define MP_THREAD_GIL_EXIT() do { assert(gil); gil = false; } while (0)
#define MP_THREAD_GIL_ENTER() acquire()
uint64_t coffee_brew_tick(void) { return now; }
void coffee_control_wait_tick(void) {
    assert(gil && coffee_test_vm_pending() && allocations);
    now += 1000000;
    ++waits;
    if (finish_on_wait) coffee_vm_call_complete();
}
static void esp_restart(void) { abort(); }
static void acquire(void);
bool coffee_test_client_detach(void) {
    assert(gil && !coffee_test_vm_pending() && !allocations);
    ++detaches;
    return true;
}
static void *coffee_uart_binding_scratch_alloc(size_t bytes) {
    assert(gil && !coffee_test_vm_pending());
    ++allocations;
    return calloc(1, bytes);
}
void coffee_slot_free(uint8_t *block) {
    assert(gil && !coffee_test_vm_pending() && allocations && block);
    --allocations;
    free(block);
}
#define m_new_obj(type) ((type *)malloc(sizeof(type)))
#define m_del_obj(type, object) free(object)
static unsigned queries;
static mp_obj_t coffee_uart_brew_status(void);
void coffee_brew_runtime_snapshot(coffee_brew_status_t *value,
                                  coffee_brew_revocation_t *revocation) {
    assert(gil && !coffee_test_vm_pending());
    value->command_id = ++queries;
    revocation->count = 40 + queries;
}
static mp_obj_t brew_status_object(const coffee_brew_reply_t *reply) {
    // A finalizer can reenter a status query during Python allocation.
    // The nested read must not replace the first command or its history.
    if (!allocations) {
        uint32_t id = reply->status.command_id;
        if (id == 1) assert(coffee_uart_brew_status() == 2);
        assert(reply->status.command_id == id && reply->revocation.count == 40 + id);
        return id;
    }
    assert(gil && !coffee_test_vm_pending() && allocations && active);
    if (boxing_fails) longjmp(active->frame, 1);
    assert(reply->revocation.count == 35);
    return reply->status.command_id;
}
#include "binding.inc"

static void acquire(void) {
    assert(!gil && !coffee_test_vm_pending());
    gil = true;
    if (reset) {
        coffee_uart_native_soft_reset_cleanup();
        longjmp(caught, 3);  // the old VM thread never resumes
    }
}
coffee_brew_command_result_t coffee_brew_runtime_command(
        const coffee_brew_command_t *command, uint32_t timeout, coffee_brew_status_t *status,
        coffee_brew_revocation_t *revocation) {
    assert(command && timeout == 80 && !gil && coffee_test_vm_pending() == 1);
    assert(status && allocations);
    status->command_id = 71;
    revocation->count = 35;
    return result;
}
int main(void) {
    assert(coffee_uart_brew_status() == 1 && queries == 2);
    // A caller can finish while a newer reply is still linked. Free
    // only the matching node, then let teardown retire the other one.
    coffee_brew_reply_t *a = coffee_vm_reply_register(
        coffee_uart_binding_scratch_alloc(coffee_vm_reply_bytes()));
    coffee_brew_reply_t *b = coffee_vm_reply_register(
        coffee_uart_binding_scratch_alloc(coffee_vm_reply_bytes()));
    assert(a != b && allocations == 2);
    b->status.command_id = 37;
    coffee_vm_reply_release(a);
    assert(b->status.command_id == 37 && allocations == 1);
    coffee_vm_call_begin();
    assert(!coffee_machine_detach());
    assert(now == 8000000 && allocations == 1 && waits == 8 && !detaches);
    // The old reply is still writable after a timeout.
    b->status.command_id = 38;
    finish_on_wait = true;
    assert(coffee_machine_detach());
    assert(!allocations && waits == 9 && detaches == 1);
    coffee_brew_command_t cmd = {0};
    assert(brew_issue_command(&cmd, 80) == 71);
    assert(!allocations);
    boxing_fails = true;
    if (!setjmp(caught)) { brew_issue_command(&cmd, 80); abort(); }
    assert(!allocations);
    boxing_fails = false;
    result = COFFEE_BREW_RESULT_INVALID_CONFIG;
    switch (setjmp(caught)) {
    case 0: brew_issue_command(&cmd, 80); abort();
    case 4: break;
    default: abort();
    }
    assert(gil && !allocations);
    result = COFFEE_BREW_RESULT_TIMEOUT;
    if (!setjmp(caught)) { brew_issue_command(&cmd, 80); abort(); }
    assert(!allocations);
    result = COFFEE_BREW_RESULT_OK;
    reset = true;
    if (!setjmp(caught)) { brew_issue_command(&cmd, 80); abort(); }
    assert(!allocations && detaches == 2);
    reset = false;
    assert(brew_issue_command(&cmd, 80) == 71);
    assert(!allocations && !coffee_test_vm_pending());
}
