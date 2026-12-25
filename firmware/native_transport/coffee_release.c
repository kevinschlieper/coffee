#include "py/obj.h"
#include "py/runtime.h"
#include "py/stream.h"
#include "py/mperrno.h"
#include "coffee_release_assets.h"

#include <stddef.h>
#include <stdint.h>
#include <string.h>

extern const char coffee_release_payload_id[];
extern const char coffee_release_payload_identity_marker[];
extern const char coffee_firmware_version[];
extern const char coffee_firmware_version_marker[];

static mp_obj_t coffee_release_version(void) {
    size_t size = coffee_release_identity_size(true, coffee_firmware_version_marker,
                                               coffee_firmware_version);
    if (!size) {
        mp_raise_msg(&mp_type_RuntimeError, MP_ERROR_TEXT("firmware version is inconsistent"));
    }
    return mp_obj_new_str(coffee_firmware_version, size);
}
static MP_DEFINE_CONST_FUN_OBJ_0(coffee_release_version_obj, coffee_release_version);

static mp_obj_t coffee_release_id(void) {
    size_t size = coffee_release_identity_size(false, coffee_release_payload_identity_marker,
                                               coffee_release_payload_id);
    if (!size) {
        mp_raise_msg(&mp_type_RuntimeError,
                     MP_ERROR_TEXT("release identity marker is inconsistent"));
    }
    return mp_obj_new_str(coffee_release_payload_id, size);
}
static MP_DEFINE_CONST_FUN_OBJ_0(coffee_release_id_obj, coffee_release_id);

static mp_obj_t coffee_release_size(void) {
    return mp_obj_new_int_from_uint(coffee_release_payload_size);
}
static MP_DEFINE_CONST_FUN_OBJ_0(coffee_release_size_obj, coffee_release_size);

static mp_obj_t coffee_release_read(mp_obj_t offset_obj, mp_obj_t length_obj) {
    mp_int_t offset = mp_obj_get_int(offset_obj);
    mp_int_t length = mp_obj_get_int(length_obj);
    size_t size = coffee_release_read_size(coffee_release_payload_size, offset, length, true);
    if (size == SIZE_MAX) {
        mp_raise_ValueError(MP_ERROR_TEXT("release payload range is invalid"));
    }
    return mp_obj_new_bytes(coffee_release_payload + offset, size);
}
static MP_DEFINE_CONST_FUN_OBJ_2(coffee_release_read_obj, coffee_release_read);

typedef struct {
    mp_obj_base_t base;
    const uint8_t *data;
    size_t length;
    size_t offset;
    bool closed;
} coffee_release_file_t;

static mp_uint_t coffee_release_file_read(mp_obj_t object, void *buffer,
                                         mp_uint_t size, int *error) {
    coffee_release_file_t *file = MP_OBJ_TO_PTR(object);
    if (file->closed) {
        *error = MP_EBADF;
        return MP_STREAM_ERROR;
    }
    size = coffee_release_read_size(file->length, file->offset, size, false);
    if (size == SIZE_MAX) {
        *error = MP_EINVAL;
        return MP_STREAM_ERROR;
    }
    if (size == 0) return 0;
    memcpy(buffer, file->data + file->offset, size);
    file->offset += size;
    return size;
}

static mp_uint_t coffee_release_file_ioctl(mp_obj_t object, mp_uint_t request,
                                          uintptr_t argument, int *error) {
    coffee_release_file_t *file = MP_OBJ_TO_PTR(object);
    if (request == MP_STREAM_CLOSE) {
        file->closed = true;
        return 0;
    }
    if (file->closed) {
        *error = MP_EBADF;
        return MP_STREAM_ERROR;
    }
    if (request == MP_STREAM_SEEK) {
        struct mp_stream_seek_t *seek = (struct mp_stream_seek_t *)argument;
        size_t next = coffee_release_seek(file->length, file->offset, seek->whence, seek->offset);
        if (next == SIZE_MAX) {
            *error = MP_EINVAL;
            return MP_STREAM_ERROR;
        }
        file->offset = next;
        seek->offset = next;
        return 0;
    }
    *error = MP_EINVAL;
    return MP_STREAM_ERROR;
}

static const mp_rom_map_elem_t coffee_release_file_locals_table[] = {
    {MP_ROM_QSTR(MP_QSTR_read), MP_ROM_PTR(&mp_stream_read_obj)},
    {MP_ROM_QSTR(MP_QSTR_readinto), MP_ROM_PTR(&mp_stream_readinto_obj)},
    {MP_ROM_QSTR(MP_QSTR_seek), MP_ROM_PTR(&mp_stream_seek_obj)},
    {MP_ROM_QSTR(MP_QSTR_tell), MP_ROM_PTR(&mp_stream_tell_obj)},
    {MP_ROM_QSTR(MP_QSTR_close), MP_ROM_PTR(&mp_stream_close_obj)},
    {MP_ROM_QSTR(MP_QSTR___enter__), MP_ROM_PTR(&mp_identity_obj)},
    {MP_ROM_QSTR(MP_QSTR___exit__), MP_ROM_PTR(&mp_stream___exit___obj)},
};
static MP_DEFINE_CONST_DICT(coffee_release_file_locals,
                            coffee_release_file_locals_table);
static const mp_stream_p_t coffee_release_file_stream = {
    .read = coffee_release_file_read,
    .ioctl = coffee_release_file_ioctl,
};
static MP_DEFINE_CONST_OBJ_TYPE(
    coffee_release_file_type, MP_QSTR_EmbeddedFile, MP_TYPE_FLAG_NONE,
    protocol, &coffee_release_file_stream,
    locals_dict, &coffee_release_file_locals
);

static mp_obj_t coffee_release_open(mp_obj_t path_object) {
    size_t length;
    const char *path = mp_obj_str_get_data(path_object, &length);
    size_t index = coffee_release_asset_index(coffee_release_assets, coffee_release_asset_count,
                                              coffee_release_payload_size, path, length);
    if (index == SIZE_MAX) mp_raise_OSError(MP_ENOENT);

    const coffee_release_asset_t *asset = &coffee_release_assets[index];
    coffee_release_file_t *file = mp_obj_malloc(coffee_release_file_t, &coffee_release_file_type);
    file->data = coffee_release_payload + asset->offset;
    file->length = asset->length;
    file->offset = 0;
    file->closed = false;
    return MP_OBJ_FROM_PTR(file);
}
static MP_DEFINE_CONST_FUN_OBJ_1(coffee_release_open_obj, coffee_release_open);

static const mp_rom_map_elem_t coffee_release_globals_table[] = {
    {MP_ROM_QSTR(MP_QSTR___name__), MP_ROM_QSTR(MP_QSTR_coffee_release)},
    {MP_ROM_QSTR(MP_QSTR_release_id), MP_ROM_PTR(&coffee_release_id_obj)},
    {MP_ROM_QSTR(MP_QSTR_version), MP_ROM_PTR(&coffee_release_version_obj)},
    {MP_ROM_QSTR(MP_QSTR_size), MP_ROM_PTR(&coffee_release_size_obj)},
    {MP_ROM_QSTR(MP_QSTR_read), MP_ROM_PTR(&coffee_release_read_obj)},
    {MP_ROM_QSTR(MP_QSTR_open), MP_ROM_PTR(&coffee_release_open_obj)},
};
static MP_DEFINE_CONST_DICT(coffee_release_globals,
                            coffee_release_globals_table);

const mp_obj_module_t coffee_release_module = {
    .base = {&mp_type_module},
    .globals = (mp_obj_dict_t *)&coffee_release_globals,
};

MP_REGISTER_MODULE(MP_QSTR_coffee_release, coffee_release_module);
