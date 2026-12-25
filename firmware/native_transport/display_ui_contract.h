#ifndef COFFEE_DISPLAY_UI_CONTRACT_H
#define COFFEE_DISPLAY_UI_CONTRACT_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#define COFFEE_DISPLAY_UI_TEXT_BYTES 24U

typedef enum {
    COFFEE_DISPLAY_UI_FONT_FONT0 = 0,
    COFFEE_DISPLAY_UI_FONT_DEJAVU9,
    COFFEE_DISPLAY_UI_FONT_DEJAVU12,
    COFFEE_DISPLAY_UI_FONT_DEJAVU18,
    COFFEE_DISPLAY_UI_FONT_DEJAVU40,
    COFFEE_DISPLAY_UI_FONT_DEJAVU24,
    COFFEE_DISPLAY_UI_FONT_DEJAVU56,
    COFFEE_DISPLAY_UI_FONT_COUNT
} coffee_display_ui_font_t;

#ifdef __cplusplus
extern "C" {
#endif
uint8_t coffee_display_field(const char *name, size_t length);
bool coffee_display_ui_text_valid(const char *value, size_t length, size_t capacity);
bool coffee_display_ui_font_name(const char *value, size_t length, uint8_t *font);
#ifdef __cplusplus
}
#endif

#endif
