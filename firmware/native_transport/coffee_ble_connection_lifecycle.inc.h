static void startup_deadline_callback(void *argument) {
    (void)argument;
    coffee_scale_timeout(ESP_ERR_TIMEOUT);
}

static void format_address(const uint8_t address[6], char output[18]) {
    static const char hex[] = "0123456789ABCDEF";
    for (unsigned i = 0; i < 6; ++i) {
        uint8_t byte = address[5 - i];
        output[3 * i] = hex[byte >> 4];
        output[3 * i + 1] = hex[byte & 15];
        output[3 * i + 2] = i == 5 ? '\0' : ':';
    }
}
