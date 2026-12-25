// Minimal MicroPython surface for the service admission replay. Protect
// the VM page while the native side runs to catch any post-GIL read.
#include <stdlib.h>
#include <sys/mman.h>
#include <unistd.h>

typedef uintptr_t mp_obj_t;
typedef struct { void *buf; size_t len; } mp_buffer_info_t;
static size_t vm_page_bytes;
static mp_buffer_info_t vm_input;
static bool vm_held = true;
static void *vm_scratch;
static void *vm_page(const void *src, size_t len) {
    vm_page_bytes = (size_t)sysconf(_SC_PAGESIZE);
    vm_input.buf = mmap(NULL, vm_page_bytes, PROT_READ | PROT_WRITE,
                        MAP_PRIVATE | MAP_ANON, -1, 0);
    assert(vm_input.buf != MAP_FAILED && len <= vm_page_bytes);
    memcpy(vm_input.buf, src, len);
    vm_input.len = len;
    return vm_input.buf;
}
#define mp_obj_is_type(o, type) ((void *)(o) == vm_input.buf)
#define mp_raise_TypeError(...) abort()
#define mp_raise_ValueError(...) abort()
#define control_raise_native_error(...) abort()
#define copy_text_arg(out, cap, o, rev) snprintf(out, cap, "%s", (const char *)(o))
#define control_integer(o, ...) ((uint32_t)(o))
#define mp_get_buffer_raise(o, out, how) do { assert((void *)(o) == vm_input.buf); *(out) = vm_input; } while (0)
static void *coffee_uart_binding_scratch_alloc(size_t bytes) {
    assert(vm_held && !vm_scratch);
    return vm_scratch = calloc(1, bytes);
}
static void heap_caps_free(void *block) {
    assert(block && block == vm_scratch);
    free(block);
    vm_scratch = NULL;
}
static void binding_leave_vm(void) {
    assert(vm_scratch && vm_held);
    assert(!mprotect(vm_input.buf, vm_page_bytes, PROT_NONE));
    vm_held = false;
}
static void binding_return_to_vm(void) {
    assert(!vm_scratch && !vm_held && !s_control_lock_held);
    vm_held = true;
}
static mp_obj_t control_request_receipt_object(const coffee_control_request_receipt_t *receipt) {
    assert(vm_held && !receipt->duplicate);
    return receipt->control_result;
}
