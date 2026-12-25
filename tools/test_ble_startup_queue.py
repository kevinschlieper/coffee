"""Host witness for production BLE startup queue allocation and rollback."""
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from tools.native_source import read_native_source
from tools.rust_host import rust_link_args


ROOT = Path(__file__).resolve().parents[1]
BLE_SOURCE = ROOT / "firmware/native_transport/coffee_ble.c"


def extract_function(source, signature):
    start = source.index(signature)
    body_start = source.index("{", start)
    depth = 0
    for index in range(body_start, len(source)):
        if source[index] == "{":
            depth += 1
        elif source[index] == "}":
            depth -= 1
            if depth == 0:
                return source[start:index + 1]
    raise AssertionError("unterminated production function: " + signature)


class BleStartupQueueTests(unittest.TestCase):
    def test_controller_start_rejects_insufficient_dma_memory(self):
        compiler = shutil.which("cc")
        if compiler is None:
            self.skipTest("cc is required for the native BLE startup witness")
        source_text = read_native_source(BLE_SOURCE)
        heap = extract_function(source_text, "void coffee_scale_heap(")
        production = extract_function(source_text, "static int start_nimble(")
        guard = extract_function(source_text, "bool IRAM_ATTR coffee_radio_starting_here(")
        harness = r'''
#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>
#include <assert.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#define IRAM_ATTR
typedef void *TaskHandle_t;
static int owner, other;
static TaskHandle_t radio_starting, active = &owner;
static bool isr;
static TaskHandle_t xTaskGetCurrentTaskHandle(void) { return active; }
static bool xPortInIsrContext(void) { return isr; }
''' + guard + r'''
typedef struct { int filled; } wifi_ap_record_t;
#define ESP_OK 0
static int esp_wifi_sta_get_ap_info(wifi_ap_record_t *);
#include "display_wifi.h"
#include "wifi_coex_log.h"
static int esp_wifi_sta_get_ap_info(wifi_ap_record_t *record) {
    const int before = logged;
    coffee_wifi_log(1, "wifi", "fault %d", 3);
    assert(logged == before);
    isr = true;
    coffee_wifi_log(1, "wifi", "fault %d", 3);
    isr = false;
    active = &owner;
    coffee_wifi_log(1, "wifi", "fault %d", 3);
    active = &other;
    assert(logged == before + 2);
    return record->filled ? ESP_OK : -1;
}
#define MALLOC_CAP_INTERNAL 1
#define MALLOC_CAP_DMA 2
#define MALLOC_CAP_8BIT 4
#define ESP_ERR_NO_MEM 0x101
#define MALLOC_CAP_SPIRAM 8
#include "scale_manager.h"
static bool owned;
void coffee_scale_lifecycle_enter(void) { assert(!owned); owned = true; }
void coffee_scale_leave(void) { assert(owned); owned = false; }
extern int32_t coffee_test_controller_start(int32_t, int (*)(void));
static nimble_init_memory_t snapshot(void) {
    coffee_scale_memory_t m;
    coffee_scale_lifecycle_enter();
    coffee_scale_memory_locked(&m);
    coffee_scale_leave();
    return m.nimble;
}
#define nimble_init_memory (snapshot())
static uint32_t available, largest;
static int calls;
static uint32_t heap_caps_get_free_size(uint32_t caps) {
    assert(!owned && caps == 7); return available;
}
static uint32_t heap_caps_get_largest_free_block(uint32_t caps) {
    assert(!owned && caps == 7); return largest;
}
''' + heap + r'''
static int nimble_port_init(void) {
    assert(nimble_init_memory.attempted && !nimble_init_memory.complete);
    coffee_wifi_log(1, "wifi", "fault %d", 3);
    assert(logged == 0);
    active = &other;
    coffee_wifi_log(1, "wifi", "fault %d", 3);
    active = &owner;
    isr = true;
    coffee_wifi_log(1, "wifi", "fault %d", 3);
    isr = false;
    assert(logged == 2);
    calls++; available -= 12345; largest = 8192; return 123;
}
''' + production + r'''
int main(void) {
    available = 40 * 1024 - 1; largest = 32 * 1024;
    assert(coffee_test_controller_start(ESP_ERR_NO_MEM, start_nimble) == ESP_ERR_NO_MEM && calls == 0);
    assert(!nimble_init_memory.attempted && nimble_init_memory.complete);
    assert(nimble_init_memory.before_free == available);
    assert(nimble_init_memory.result == ESP_ERR_NO_MEM);
    available = 64 * 1024; largest = 16 * 1024 - 1;
    assert(coffee_test_controller_start(ESP_ERR_NO_MEM, start_nimble) == ESP_ERR_NO_MEM && calls == 0);
    available = 40 * 1024; largest = 16 * 1024;
    assert(coffee_test_controller_start(ESP_ERR_NO_MEM, start_nimble) == 123 && calls == 1);
    coffee_wifi_log(1, "wifi", "fault %d", 3);
    assert(logged == 3);
    active = &other;
    wifi_ap_record_t record = {0};
    assert(!coffee_display_wifi(&record));
    assert(!coffee_display_querying_here());
    record.filled = 1;
    assert(coffee_display_wifi(&record));
    assert(!coffee_display_querying_here());
    coffee_wifi_log(1, "wifi", "fault %d", 3);
    assert(logged == 8);
    assert(nimble_init_memory.attempted && nimble_init_memory.complete);
    assert(nimble_init_memory.before_free == 40 * 1024);
    assert(nimble_init_memory.before_largest == 16 * 1024);
    assert(nimble_init_memory.after_free == 40 * 1024 - 12345);
    assert(nimble_init_memory.after_largest == 8192);
    assert(nimble_init_memory.result == 123);
    return 0;
}
'''
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "controller_start.c"
            executable = Path(directory) / "controller_start"
            source.write_text(harness)
            (source.parent / "esp_attr.h").write_text("")
            (source.parent / "esp_log.h").write_text(r'''
typedef int esp_log_level_t;
static int logged;
static void esp_log_writev(int level, const char *tag, const char *fmt, va_list ap) {
    char buffer[32];
    assert(level == 1 && strcmp(tag, "wifi") == 0);
    assert(vsnprintf(buffer, sizeof(buffer), fmt, ap) == 7);
    assert(strcmp(buffer, "fault 3") == 0);
    ++logged;
}
''')
            subprocess.run([compiler, "-std=c11", "-Wall", "-Wextra", "-Werror",
                            "-I", str(source.parent),
                            "-I", str(BLE_SOURCE.parent),
                            str(source), *rust_link_args(feature="scale-host", discard_unused=True),
                            "-o", str(executable)], check=True)
            subprocess.run([str(executable)], check=True)

    def test_production_queue_allocation_rolls_back_and_can_retry(self):
        compiler = shutil.which("cc")
        if compiler is None:
            self.skipTest("cc is required for the native BLE startup witness")
        with tempfile.TemporaryDirectory() as directory:
            executable = Path(directory) / "scale_start"
            subprocess.run([compiler, "-std=c11", "-Wall", "-Wextra", "-Werror",
                            "-I", str(BLE_SOURCE.parent),
                            str(ROOT / "tools/native_transport/test_scale_start.c"),
                            *rust_link_args(feature="scale-host", discard_unused=True),
                            "-o", str(executable)], check=True)
            subprocess.run([str(executable)], check=True)
