#include "profile_fixture.h"
#include "machine_profile.h"
#include <stdlib.h>
#include <string.h>

static bool no_profile, corrupt_profile, oversize_profile;
static uint8_t *profile_buffer;
static unsigned flash_reads;
uint8_t *coffee_profile_read(size_t capacity, size_t *length, uint8_t digest[32]) {
    assert(!profile_buffer);
    ++flash_reads;
    if (no_profile) return NULL;
    const uint8_t hash[32] = PROFILE_DIGEST;
    const char document[] = PROFILE_BYTES_JSON;
    assert(sizeof(document) <= capacity);
    *length = oversize_profile ? capacity : sizeof(document) - 1;
    uint8_t *bytes = (uint8_t *)malloc(*length);
    assert(bytes);
    if (oversize_profile) memset(bytes, ' ', *length);
    memcpy(bytes, document, sizeof(document) - 1);
    memcpy(digest, hash, 32);
    if (corrupt_profile) bytes[0] = 0;
    profile_buffer = bytes;
    return bytes;
}
void coffee_profile_release(uint8_t *bytes) {
    assert(bytes && profile_buffer == bytes);
    profile_buffer = NULL;
    free(bytes);
}
