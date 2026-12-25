// Only finite Python calls that release the GIL can overlap VM teardown.
// Complete their native work before waiting to re-enter the interpreter.
// The UART workers and native control loop never enter this adapter.
#include "coffee_vm.h"

static void binding_leave_vm(void) {
    coffee_vm_call_begin();
    MP_THREAD_GIL_EXIT();
}

static void binding_return_to_vm(void) {
    coffee_vm_call_complete();
    MP_THREAD_GIL_ENTER();
}
