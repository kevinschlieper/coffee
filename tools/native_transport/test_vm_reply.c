// Exercise the real VM handoff and cleanup with the scheduler stopped
// precisely between native completion and reacquiring the GIL.
#include "brew_runtime.h"
#include <assert.h>
#include <setjmp.h>
#include <stdlib.h>

typedef uintptr_t mp_obj_t;
typedef uint32_t TickType_t;
typedef struct { jmp_buf frame; void *ret_val; } nlr_buf_t;
static jmp_buf caught;
static nlr_buf_t *active;
static unsigned binding_calls, allocations, detaches;
static bool gil = true, boxing_fails, reset;
static coffee_brew_command_result_t result;
#define nlr_push(p) (active = (p), setjmp((p)->frame))
#define nlr_pop() (active = NULL)
#define nlr_jump(x) longjmp(caught, 1)
#define mp_raise_msg(...) longjmp(caught, 2)
#define MP_THREAD_GIL_EXIT() do { assert(gil); gil = false; } while (0)
#define MP_THREAD_GIL_ENTER() acquire()
#define COFFEE_OWNER_API_TIMEOUT_MS 500
#define pdMS_TO_TICKS(t) (t)
static TickType_t xTaskGetTickCount(void) { return 12; }
static void vTaskDelay(unsigned ticks) { (void)ticks; abort(); }
static void esp_restart(void) { abort(); }
static void acquire(void);
static bool coffee_machine_detach(void) {
    assert(gil && !binding_calls && !allocations);
    ++detaches;
    return true;
}
static void *coffee_uart_binding_scratch_alloc(size_t bytes) {
    assert(gil && !binding_calls);
    ++allocations;
    return calloc(1, bytes);
}
static void heap_caps_free(void *block) {
    assert(gil && !binding_calls && allocations && block);
    --allocations;
    free(block);
}
static mp_obj_t brew_status_object(const coffee_brew_status_t *status) {
    assert(gil && !binding_calls && allocations && active);
    if (boxing_fails) longjmp(active->frame, 1);
    return status->command_id;
}
#include "binding.inc"

static void acquire(void) {
    assert(!gil && !binding_calls);
    gil = true;
    if (reset) {
        coffee_uart_native_soft_reset_cleanup();
        longjmp(caught, 3);  // the old VM thread never resumes
    }
}
coffee_brew_command_result_t coffee_brew_runtime_command(
        const coffee_brew_command_t *command, uint32_t timeout, coffee_brew_status_t *status) {
    assert(command && timeout == 80 && !gil && binding_calls == 1);
    assert(brew_replies && status == &brew_replies->status);
    status->command_id = 71;
    return result;
}
int main(void) {
    coffee_brew_command_t cmd = {0};
    assert(brew_issue_command(&cmd, 80) == 71);
    assert(!allocations && !brew_replies);
    boxing_fails = true;
    if (!setjmp(caught)) { brew_issue_command(&cmd, 80); abort(); }
    assert(!allocations && !brew_replies);
    boxing_fails = false;
    result = COFFEE_BREW_RESULT_TIMEOUT;
    if (!setjmp(caught)) { brew_issue_command(&cmd, 80); abort(); }
    assert(!allocations && !brew_replies);
    result = COFFEE_BREW_RESULT_OK;
    reset = true;
    if (!setjmp(caught)) { brew_issue_command(&cmd, 80); abort(); }
    assert(!allocations && !brew_replies && detaches == 1);
    reset = false;
    assert(brew_issue_command(&cmd, 80) == 71);
    assert(!allocations && !brew_replies && !binding_calls);
}
