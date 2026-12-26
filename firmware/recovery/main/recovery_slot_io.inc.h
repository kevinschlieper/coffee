// Synchronous recovery drivers. app_main lends the partition for a single
// call. The file lifetime belongs to the Rust transfer, including on failure.
uint64_t coffee_recover_clock(void) { return (uint64_t)esp_timer_get_time(); }

uint32_t coffee_recover_stat(uint8_t slot) {
    const char *path = usb_poc_slot_path(slot);
    struct stat info;
    if (path == NULL || stat(path, &info) != 0 ||
        info.st_size < 0 || (uint64_t)info.st_size > UINT32_MAX) return 0;
    return (uint32_t)info.st_size;
}
FILE *coffee_recover_open(uint8_t slot) {
    const char *path = usb_poc_slot_path(slot);
    return path != NULL ? fopen(path, "rb") : NULL;
}
uint32_t coffee_recover_read(FILE *file, uint8_t *out, uint32_t count) {
    return (uint32_t)fread(out, 1, count, file);
}
bool coffee_recover_close(FILE *file) { return fclose(file) == 0; }

bool coffee_recover_erase(const esp_partition_t *partition, uint32_t count) {
    return esp_partition_erase_range(partition, 0, count) == ESP_OK;
}
bool coffee_recover_write(const esp_partition_t *partition, uint32_t offset,
                          const uint8_t *bytes, uint32_t count) {
    return esp_partition_write(partition, offset, bytes, count) == ESP_OK;
}
bool coffee_recover_select(const esp_partition_t *partition) {
    return select_main(partition);
}
