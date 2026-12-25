#include "profile_fixture.h"
#include "machine_profile.h"
#include <stdlib.h>
#include <string.h>

static bool no_profile;
static unsigned flash_reads;
uint8_t *coffee_profile_read(size_t *length, uint8_t digest[32]) {
    ++flash_reads;
    if (no_profile) return NULL;
    const uint8_t hash[32] = PROFILE_DIGEST;
    const char document[] = PROFILE_BYTES_JSON;
    *length = sizeof(document) - 1;
    uint8_t *bytes = (uint8_t *)malloc(*length);
    assert(bytes);
    memcpy(bytes, document, *length);
    memcpy(digest, hash, 32);
    return bytes;
}
