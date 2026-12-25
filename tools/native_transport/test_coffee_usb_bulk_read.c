#include "coffee_usb_bulk_read.h"

#include <stdbool.h>
#include <stdio.h>
#include <setjmp.h>
#include <assert.h>
#include <string.h>

#define RING_BYTES 260U
#define DATA_BYTES 1024U

typedef struct {
    uint8_t ring[RING_BYTES];
    size_t get_index;
    size_t put_index;
    uint8_t source[DATA_BYTES];
    size_t source_bytes;
    size_t source_index;
    unsigned poll_count;
    unsigned yield_count;
    uint64_t now_ms;
} fake_usb_t;

#define CHECK(expression) do { \
    if (!(expression)) { \
        fprintf(stderr, "CHECK failed at %s:%d: %s\n", \
                __FILE__, __LINE__, #expression); \
        return false; \
    } \
} while (0)

static size_t ring_available(const fake_usb_t *usb) {
    return (RING_BYTES + usb->put_index - usb->get_index) % RING_BYTES;
}

static size_t ring_free(const fake_usb_t *usb) {
    return RING_BYTES - ring_available(usb) - 1U;
}

static fake_usb_t *active;
static unsigned vm_yields, tick_yields, clock_reads;

uint32_t coffee_usb_ring(uint8_t *destination, uint32_t capacity) {
    fake_usb_t *usb = active;
    size_t count = ring_available(usb);
    if (count > capacity) count = capacity;
    for (size_t i = 0; i < count; ++i) {
        destination[i] = usb->ring[usb->get_index];
        usb->get_index = (usb->get_index + 1U) % RING_BYTES;
    }
    return count;
}

// Exercise the real readinto binding with a movable VM destination.
typedef uintptr_t mp_obj_t;
typedef int32_t mp_int_t;
typedef struct { uint8_t *buf; size_t len; } mp_buffer_info_t;
static mp_buffer_info_t view;
static uint8_t alternate[DATA_BYTES];
static int mp_interrupt_char = -1;
static jmp_buf raised;
static enum { SAME, CONVERT, POLLING, YIELDING, SHRINK } mutation;
#define MICROPY_HW_USB_CDC 1
#define MICROPY_HW_ESP_USB_SERIAL_JTAG 0
#define MP_BUFFER_WRITE 1
#define COFFEE_USB_MAX_READ_BYTES (64U * 1024U)
#define COFFEE_USB_MAX_TIMEOUT_MS 10000
#define mp_raise_ValueError(...) longjmp(raised, 1)
#define mp_raise_msg(...) longjmp(raised, 2)
#define mp_obj_new_int_from_uint(n) ((mp_obj_t)(n))
static void move_buffer(void) {
    assert(view.buf && view.buf != alternate && view.len <= DATA_BYTES);
    memcpy(alternate, view.buf, view.len);
    memset(view.buf, 0x5a, view.len);
    view.buf = alternate;
}
static mp_int_t mp_obj_get_int(mp_obj_t value) {
    if (mutation == CONVERT) move_buffer();
    return (mp_int_t)value;
}
static void mp_get_buffer_raise(mp_obj_t obj, mp_buffer_info_t *out, int access) {
    assert(obj == (mp_obj_t)&view && access == MP_BUFFER_WRITE);
    *out = view;
}

void coffee_usb_poll(void) {
    fake_usb_t *usb = active;
    if (mutation == POLLING && !usb->poll_count) move_buffer();
    if (mutation == SHRINK) --view.len;
    ++usb->poll_count;
    size_t count = usb->source_bytes - usb->source_index;
    if (count > ring_free(usb)) count = ring_free(usb);
    for (size_t i = 0; i < count; ++i) {
        usb->ring[usb->put_index] = usb->source[usb->source_index++];
        usb->put_index = (usb->put_index + 1U) % RING_BYTES;
    }
}

void coffee_usb_yield(void) {
    if (mutation == YIELDING && !vm_yields) {
        move_buffer();
        active->source_bytes = 3;
    }
    ++vm_yields;
    ++active->yield_count;
    ++active->now_ms;
}

void coffee_usb_pause(void) {
    ++tick_yields;
    ++active->yield_count;
    ++active->now_ms;
}

uint64_t coffee_usb_clock_ms(void) {
    ++clock_reads;
    return active->now_ms;
}

#include "readinto.inc"

static size_t readinto(uint8_t *destination, size_t length, int timeout) {
    view = (mp_buffer_info_t){.buf = destination, .len = length};
    const mp_obj_t args[] = {(mp_obj_t)&view, (mp_obj_t)timeout};
    return coffee_usb_readinto(2, args);
}

static void fill_source(fake_usb_t *usb, size_t length) {
    active = usb;
    vm_yields = tick_yields = clock_reads = 0;
    memset(usb, 0, sizeof(*usb));
    usb->source_bytes = length;
    for (size_t i = 0; i < length; ++i) {
        usb->source[i] = (uint8_t)(i * 73U + 19U);
    }
    if (length >= 3) {
        usb->source[0] = '\r';
        usb->source[1] = '\0';
        usb->source[2] = 0x03;
    }
}

static bool test_binary_bytes_and_poll_amortization(void) {
    fake_usb_t usb;
    fill_source(&usb, DATA_BYTES);
    uint8_t received[DATA_BYTES];
    CHECK(readinto(received, sizeof(received), 5) ==
          sizeof(received));
    CHECK(memcmp(received, usb.source, sizeof(received)) == 0);
    CHECK(received[0] == '\r' && received[1] == '\0' && received[2] == 0x03);
    CHECK(usb.poll_count == 4);
    CHECK(usb.poll_count < sizeof(received) / 100U);
    CHECK(usb.yield_count == 0);
    return true;
}

static bool test_timeout_returns_exact_partial_bytes(void) {
    fake_usb_t usb;
    fill_source(&usb, 300);
    uint8_t received[500];
    memset(received, 0xA5, sizeof(received));
    size_t count = readinto(received, sizeof(received), 2);
    CHECK(count == 300);
    CHECK(memcmp(received, usb.source, count) == 0);
    for (size_t i = count; i < sizeof(received); ++i) {
        CHECK(received[i] == 0xA5);
    }
    CHECK(usb.source_index == 300);
    CHECK(usb.poll_count == 4);
    CHECK(usb.yield_count == 2);
    CHECK(usb.now_ms == 2 && vm_yields == 2 && tick_yields == 0);
    return true;
}

static bool test_prebuffered_input_does_not_poll_usb(void) {
    fake_usb_t usb;
    fill_source(&usb, 3);
    usb.ring[0] = '\r';
    usb.ring[1] = '\0';
    usb.ring[2] = 0x03;
    usb.put_index = 3;
    uint8_t received[3] = {};
    CHECK(readinto(received, sizeof(received), 1) == 3);
    CHECK(received[0] == '\r' && received[1] == '\0' && received[2] == 0x03);
    CHECK(usb.poll_count == 0 && clock_reads == 1);
    CHECK(usb.yield_count == 0);
    return true;
}

static bool test_bounded_empty_poll_yield_interval(void) {
    fake_usb_t usb;
    fill_source(&usb, 300);
    uint8_t received[500];
    coffee_usb_bulk_read_stats_t stats = {};
    size_t count = coffee_usb_bulk_read(received, sizeof(received), 2, &stats);
    CHECK(count == 300);
    CHECK(memcmp(received, usb.source, count) == 0);
    CHECK(usb.poll_count == 10);
    CHECK(usb.yield_count == 2);
    CHECK(usb.now_ms == 2 && vm_yields == 0 && tick_yields == 2);
    CHECK(stats.bytes_read == count);
    CHECK(stats.poll_count == usb.poll_count);
    CHECK(stats.yield_count == usb.yield_count);
    return true;
}

static bool test_vm_short_read_without_diagnostics(void) {
    fake_usb_t usb;
    fill_source(&usb, 1);
    usb.now_ms = UINT64_MAX;
    uint8_t bytes[2] = {0, 0xa5};
    CHECK(readinto(bytes, 2, 2) == 1);
    CHECK(bytes[0] == usb.source[0] && bytes[1] == 0xa5);
    CHECK(usb.now_ms == 1 && vm_yields == 2 && tick_yields == 0);
    return true;
}

static bool test_reacquire_after_callback(void) {
    for (mutation = CONVERT; mutation <= YIELDING; ++mutation) {
        fake_usb_t usb;
        fill_source(&usb, 3);
        // Deliver one byte before the VM runs, then the remaining two.
        if (mutation == YIELDING) usb.source_bytes = 1;
        uint8_t original[3] = {0};
        CHECK(readinto(original, sizeof(original), 5) == 3);
        CHECK(!memcmp(alternate, usb.source, 3));
        CHECK(original[0] == 0x5a && original[1] == 0x5a && original[2] == 0x5a);
    }
    // A changed capacity must be noticed before consuming the next byte.
    static fake_usb_t usb;
    fill_source(&usb, 3);
    static uint8_t bytes[3];
    mutation = SHRINK;
    if (!setjmp(raised)) {
        (void)readinto(bytes, sizeof(bytes), 5);
        return false;
    }
    CHECK(usb.poll_count == 1 && ring_available(&usb) == 3 && !bytes[0]);
    mutation = SAME;
    return true;
}

int main(void) {
    if (!test_reacquire_after_callback() ||
        !test_vm_short_read_without_diagnostics() ||
        !test_binary_bytes_and_poll_amortization() ||
        !test_timeout_returns_exact_partial_bytes() ||
        !test_prebuffered_input_does_not_poll_usb() ||
        !test_bounded_empty_poll_yield_interval()) return 1;
    return 0;
}
