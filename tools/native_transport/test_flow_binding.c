// Run the VM argument decoder, Rust admission, live publication and status
// projection together. Only object access and platform operations are simulated.
#include "data_plane.h"
#include <assert.h>
#include <setjmp.h>
#include <stdlib.h>

static bool locked;
void coffee_brew_enter(void) { assert(!locked); locked = true; }
void coffee_brew_leave(void) { assert(locked); locked = false; }
void coffee_data_plane_pump_strength_startup_notify(void) { assert(!locked); }
void coffee_drive_start_locked(void);

typedef double mp_obj_t;
typedef int32_t mp_int_t;
typedef float mp_float_t;
enum { mp_const_true = -101, mp_const_false = -102, mp_const_none = -103,
       curve = -104, prior = -105, convert = -106 };
#define MP_ARRAY_SIZE(x) (sizeof(x) / sizeof((x)[0]))
#define MP_ERROR_TEXT(s) (s)
static jmp_buf error;
static const char *raised;
static _Noreturn void mp_raise_ValueError(const char *message) {
    assert(!locked);
    raised = message;
    longjmp(error, 1);
}
#define mp_raise_TypeError mp_raise_ValueError
static mp_obj_t list[10 + COFFEE_PUMP_FLOW_DELAY_CANDIDATES];
static void mp_obj_get_array(mp_obj_t obj, size_t *length, mp_obj_t **items) {
    assert(obj == curve || obj == prior);
    *length = obj == curve ? 0 : MP_ARRAY_SIZE(list);
    *items = list;
}
static bool mp_obj_is_int(mp_obj_t obj) { return obj == (mp_int_t)obj; }
static mp_int_t mp_obj_get_int(mp_obj_t obj) {
    if (obj == convert) {
        // Calling __int__ empties the original list. Later conversions
        // must see the sequence passed at admission.
        memset(list, 0, sizeof(list));
        return 1;
    }
    return (mp_int_t)obj;
}
static mp_float_t mp_obj_get_float(mp_obj_t obj) { return (mp_float_t)obj; }
#include "binding.inc"

static mp_obj_t args[] = {mp_const_true, 2750, 1.7822627, .1591696, .1,
                          .08, 10, 9000, 4000, curve, curve, 0, prior};
static void publish(const char *expected) {
    if (setjmp(error)) {
        assert(expected && raised && strcmp(raised, expected) == 0);
        return;
    }
    assert(coffee_uart_pump_flow_configure(MP_ARRAY_SIZE(args), args) == mp_const_true);
    assert(!expected);
}

int main(void) {
    coffee_brew_enter();
    coffee_drive_start_locked();
    coffee_brew_leave();
    list[0] = 1;
    list[1] = 17;
    list[4] = args[1];
    list[5] = args[2];
    list[6] = args[3];
    list[7] = 4;
    list[8] = 2;
    list[9] = .25;
    publish("invalid_target_flow_learning_state");
    list[8] = 0;
    list[30] = -1;
    args[2] = 11;
    publish("invalid_target_flow_settings");
    args[2] = list[5];
    args[3] = 2.1;
    publish("invalid_target_flow_settings");
    args[3] = list[6];
    args[8] = 499;
    publish("shot integer is out of range");
    args[8] = 4000;
    list[0] = convert;
    publish(NULL);
    assert(list[1] == 0);
    args[12] = mp_const_none;
    publish("stale_revision");
    coffee_pump_strength_status_t status;
    assert(coffee_data_plane_pump_strength_status(&status) && !locked);
    assert(status.flow_revision == 1);
    assert(status.flow_learning_state.independent_observations == 17);
    assert(status.flow_learning_state.delay_log_evidence[20] == -1);
    return 0;
}
