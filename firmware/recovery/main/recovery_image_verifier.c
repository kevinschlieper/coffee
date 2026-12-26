#include "recovery_image_verifier.h"

#include <stdio.h>
#include <sys/stat.h>

#include "esp_image_format.h"
#include "mbedtls/sha256.h"

#ifndef COFFEE_OTA_VERIFY_FREAD
#define COFFEE_OTA_VERIFY_FREAD fread
#endif

_Static_assert(ESP_IMAGE_HEADER_MAGIC == 0xe9 && ESP_IMAGE_MAX_SEGMENTS == 16 &&
               sizeof(esp_image_header_t) == 24 &&
               offsetof(esp_image_header_t, magic) == 0 &&
               offsetof(esp_image_header_t, segment_count) == 1 &&
               offsetof(esp_image_header_t, hash_appended) == 23 &&
               sizeof(esp_image_segment_header_t) == 8 &&
               offsetof(esp_image_segment_header_t, data_len) == 4,
               "ESP image wire format changed");
#include "coffee_image_digest.inc.h"

uint32_t coffee_image_stat(const char *path) {
    struct stat info;
    if (stat(path, &info) != 0 || info.st_size < 0 ||
        (uint64_t)info.st_size > UINT32_MAX) return 0;
    return (uint32_t)info.st_size;
}

FILE *coffee_image_open(const char *path) { return fopen(path, "rb"); }
size_t coffee_image_read(FILE *file, uint8_t *out, size_t count) {
    return COFFEE_OTA_VERIFY_FREAD(out, 1, count, file);
}
bool coffee_image_close(FILE *file) { return fclose(file) == 0; }
