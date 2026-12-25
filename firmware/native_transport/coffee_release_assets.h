#ifndef COFFEE_RELEASE_ASSETS_H
#define COFFEE_RELEASE_ASSETS_H

#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    const char *path;
    uint32_t offset;
    uint32_t length;
} coffee_release_asset_t;

extern const uint8_t coffee_release_payload[];
extern const size_t coffee_release_payload_size;
extern const coffee_release_asset_t coffee_release_assets[];
extern const size_t coffee_release_asset_count;

// Lookup, read and seek return SIZE_MAX on error. Identity returns
// zero if the marker does not belong to the requested image.
size_t coffee_release_asset_index(const coffee_release_asset_t *table, size_t count,
                                  size_t size, const char *path, size_t path_length);
size_t coffee_release_identity_size(bool version, const char *tag, const char *value);
size_t coffee_release_read_size(size_t size, size_t position, size_t request, bool exact);
size_t coffee_release_seek(size_t size, size_t position, int32_t origin, int64_t delta);

#ifdef __cplusplus
}
#endif

#endif
