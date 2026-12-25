#pragma once

// Borrow a Python string only for the synchronous Rust copy. All callers
// hold the GIL and pass separate, fixed native storage.
enum {
    COFFEE_TOKEN, COFFEE_REVISION, COFFEE_UPDATE_ID,
    COFFEE_CAPTURE, COFFEE_SHOT_TEXT, COFFEE_REVIEW_NOTES,
};

extern bool coffee_vm_copy_text(char *out, size_t capacity,
                                const char *input, size_t length, uint8_t kind);
extern int64_t coffee_vm_timestamp(const char *input, size_t length);

static inline void copy_text_arg(char *destination, size_t capacity,
                                 mp_obj_t object, bool is_revision) {
    size_t length;
    const char *value = mp_obj_str_get_data(object, &length);
    if (!coffee_vm_copy_text(destination, capacity, value, length,
                             is_revision ? COFFEE_REVISION : COFFEE_TOKEN)) {
        mp_raise_ValueError(MP_ERROR_TEXT("invalid transport identity"));
    }
}

static inline bool coffee_vm_update_id(mp_obj_t object, char output[65], bool raise) {
    size_t length;
    const char *value = mp_obj_str_get_data(object, &length);
    if (coffee_vm_copy_text(output, 65, value, length, COFFEE_UPDATE_ID)) return true;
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

static inline void copy_display_capture_id(char *capture_id, size_t capacity,
                                           mp_obj_t object) {
    size_t length;
    const char *value = mp_obj_str_get_data(object, &length);
    if (!coffee_vm_copy_text(capture_id, capacity,
                             value, length, COFFEE_CAPTURE)) {
        mp_raise_ValueError(MP_ERROR_TEXT("capture_id must be 32 lowercase hex digits"));
    }
}

static inline void shot_copy_text(char *destination, size_t capacity,
                                  mp_obj_t object) {
    if (!mp_obj_is_str(object)) {
        mp_raise_ValueError(MP_ERROR_TEXT("shot recipe text fields must be strings"));
    }
    size_t length;
    const char *value = mp_obj_str_get_data(object, &length);
    if (!coffee_vm_copy_text(destination, capacity, value, length, COFFEE_SHOT_TEXT)) {
        if (length == 0 || length >= capacity) {
            mp_raise_ValueError(MP_ERROR_TEXT("shot recipe text field is too long"));
        }
        mp_raise_ValueError(MP_ERROR_TEXT("shot recipe text contains control bytes"));
    }
}

static inline void copy_review_notes(char *out, size_t capacity, mp_obj_t object) {
    if (!mp_obj_is_str(object)) mp_raise_ValueError(MP_ERROR_TEXT("invalid review notes"));
    size_t length;
    const char *value = mp_obj_str_get_data(object, &length);
    if (!coffee_vm_copy_text(out, capacity, value, length, COFFEE_REVIEW_NOTES)) {
        mp_raise_ValueError(MP_ERROR_TEXT("invalid review notes"));
    }
}

static inline int64_t shot_statistics_timestamp(mp_obj_t object) {
    if (!mp_obj_is_str(object)) {
        mp_raise_ValueError(MP_ERROR_TEXT(
            "shot statistics timestamps must be decimal strings"));
    }
    size_t length;
    const char *text = mp_obj_str_get_data(object, &length);
    int64_t value = coffee_vm_timestamp(text, length);
    if (value == -2) {
        mp_raise_ValueError(MP_ERROR_TEXT("shot statistics integer must contain digits only"));
    }
    if (value < 0) {
        mp_raise_ValueError(MP_ERROR_TEXT("shot statistics integer is out of range"));
    }
    return value;
}
