#pragma once

// Borrow a Python string only for the synchronous Rust copy. All callers
// hold the GIL and pass separate, fixed native storage.
enum { COFFEE_TOKEN, COFFEE_REVISION, COFFEE_UPDATE_ID };

extern bool coffee_vm_copy_identity(char *out, size_t capacity,
                                    const char *input, size_t length, uint8_t kind);

static inline void copy_text_arg(char *destination, size_t capacity,
                                 mp_obj_t object, bool is_revision) {
    size_t length;
    const char *value = mp_obj_str_get_data(object, &length);
    if (!coffee_vm_copy_identity(destination, capacity, value, length,
                                 is_revision ? COFFEE_REVISION : COFFEE_TOKEN)) {
        mp_raise_ValueError(MP_ERROR_TEXT("invalid transport identity"));
    }
}

static inline bool coffee_vm_update_id(mp_obj_t object, char output[65], bool raise) {
    size_t length;
    const char *value = mp_obj_str_get_data(object, &length);
    if (coffee_vm_copy_identity(output, 65, value, length, COFFEE_UPDATE_ID)) return true;
    if (raise) {
        if (length != 64) {
            mp_raise_ValueError(MP_ERROR_TEXT("OTA identities must be 64 hex digits"));
        }
        mp_raise_ValueError(MP_ERROR_TEXT("OTA identities must be lowercase hex"));
    }
    return false;
}

static inline void coffee_uart_copy_ota_id(mp_obj_t object, char output[65]) {
    coffee_vm_update_id(object, output, true);
}
