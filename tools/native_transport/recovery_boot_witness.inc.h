// Board and partition substitutes for the full, synchronous recovery entry.
extern void coffee_recovery_run(void);
extern void reset_board(bool low);
extern unsigned board_mounts(void);

static uint64_t esp_timer_get_time(void) { return 53; }
static const char *usb_poc_slot_path(uint8_t slot) { return slot == 0 ? good_path : NULL; }
static int esp_partition_erase_range(const esp_partition_t *p, uint32_t at, uint32_t length) {
    assert(p == &partition && !at && length <= sizeof(flash));
    ++erases;
    memset(flash, 0xff, length);
    return ESP_OK;
}
static int esp_partition_write(const esp_partition_t *p, uint32_t at,
                               const void *bytes, uint32_t length) {
    assert(p == &partition && at + length <= sizeof(flash) && erases);
    memcpy(flash + at, bytes, length);
    return ESP_OK;
}
#include "recovery_slot_io.inc.h"

static bool console_ok, confirm_ok, recovery_slot, layout_ok;
static uint32_t main_capacity;
static esp_partition_t recovery;
static bool recovery_present;
static int inspection;
static unsigned loads, confirms, restarts, flushes, failures, delays;
static uint32_t watermark = 4096;
static unsigned warnings, saved;
static bool diagnostics;
static char last_phase[64], last_error[64];
// Independent of the update journal, which opens and closes its own
// namespace while startup diagnostics remain active.
static bool prepared, initialized, init_failure, report_active;
static unsigned field, fail_field, write_errors;
void coffee_panic_record_prepare_boot(void) {
    assert(!prepared && !initialized);
    prepared = true;
}
int32_t nvs_flash_init(void) {
    assert(prepared && !initialized);
    initialized = true;
    return init_failure ? -1 : 0;
}
static int report_open(bool write, uint32_t *out) {
    assert(initialized && !init_failure && write && !report_active);
    if (!diagnostics) return -1;
    report_active = true;
    *out = 7;
    return 0;
}
static int report_step(void) {
    assert(report_active);
    return ++field == fail_field ? -19 : 0;
}
static int report_blob(const char *key, const void *value, size_t size) {
    assert(field < 2 && size && size <= sizeof(last_phase));
    assert(!strcmp(key, field ? "error" : "phase"));
    assert(memchr(value, 0, size) == (const char *)value + size - 1);
    if (!field) assert(size > 1);
    memcpy(field ? last_error : last_phase, value, size);
    return report_step();
}
uint32_t coffee_boot_stack_free(void) { return watermark; }
int32_t coffee_boot_errno(void) { return -15; }
int32_t nvs_set_u32(uint32_t h, const char *key, uint32_t value) {
    assert(h == 7 && field == 2 && !strcmp(key, "stack_free") && value == watermark);
    return report_step();
}
int32_t nvs_set_i32(uint32_t h, const char *key, int32_t value) {
    assert(h == 7 && field == 3 && !strcmp(key, "errno") && value == -15);
    return report_step();
}
static int report_commit(void) {
    assert(field == 4);
    if (!saved && !write_errors) assert(!strcmp(last_phase, "startup") && !*last_error);
    int rc = report_step();
    if (!rc) { ++saved; field = 0; }
    return rc;
}
void coffee_boot_save_error(int32_t code) {
    assert(code == -19 && field == fail_field);
    ++write_errors;
    field = fail_field = 0;
}
static void report_close(void) {
    assert(report_active && !field);
    report_active = false;
}
uint32_t coffee_recover_phase(const char *phase) {
    assert(phase && *phase);
    if (report_active) assert(!strcmp(phase, last_phase) && !*last_error);
    return watermark;
}
void coffee_boot_warning(const char *phase, uint32_t reserve) {
    assert(*phase && reserve == 2048 && watermark < reserve && !warnings);
    ++warnings;
}
bool coffee_boot_console(void) { return console_ok; }
void coffee_boot_delay(uint32_t ms) { delays += ms; }
int32_t coffee_boot_running(uint32_t *address) {
    *address = recovery_slot ? recovery.address : partition.address;
    return inspection;
}
bool coffee_boot_confirm(void) { ++confirms; return confirm_ok; }
const esp_partition_t *coffee_boot_partition(bool repair, uint32_t *address,
                                             uint32_t *capacity) {
    if (repair ? !recovery_present : !layout_ok) return NULL;
    const esp_partition_t *slot = repair ? &recovery : &partition;
    *address = slot->address;
    *capacity = repair ? slot->size : main_capacity;
    return slot;
}
void coffee_boot_loaded(const coffee_usb_ota_poc_record_t *r) {
    assert(coffee_usb_ota_poc_record_valid(r));
}
void coffee_boot_failure(const char *phase, const char *message) {
    assert(*phase && *message);
    if (report_active) assert(!strcmp(last_phase, phase) && !strcmp(last_error, message));
    ++failures;
}
void coffee_boot_flush(uint32_t ms) { assert(!report_active && ms == 200); ++flushes; }
void coffee_boot_restart(void) { assert(!report_active && delays == 600); ++restarts; }

coffee_usb_ota_poc_lookup_t seed_slots(coffee_usb_ota_poc_record_t *r) {
    assert(board_mounts() == 1);
    ++loads;
    if (lookup == 1) *r = authority;
    return (coffee_usb_ota_poc_lookup_t)lookup;
}
bool commit_authority(const coffee_usb_ota_poc_record_t *r) {
    authority = *r;
    return true;
}
bool commit_profile(
        const coffee_usb_ota_poc_recovery_profile_t *profile) {
    assert(profile->valid && profile->bytes_read);
    return true;
}
bool commit_counter(const char *key, uint64_t value) {
    assert(key && *key && value == 0);
    return true;
}

#define KV_READER
#define KV_WRITER
#define KV_PROFILE
#include "usb_nvs_host.h"

static void ready(void) {
    assert(!report_active && !field);
    prepared = initialized = init_failure = false;
    fail_field = write_errors = 0;
    reset_board(false);
    console_ok = confirm_ok = recovery_slot = layout_ok = true;
    inspection = 1;
    main_capacity = partition.size;
    recovery_present = true;
    recovery.address = partition.address + main_capacity;
    recovery.size = 0x100000;
    lookup = 0;
    confirms = restarts = failures = loads = flushes = delays = 0;
    diagnostics = true;
    warnings = saved = 0;
    watermark = 2048;
    last_phase[0] = last_error[0] = 0;
}

static void stopped(void) {
    coffee_recovery_run();
    assert(initialized && !report_active);
    assert(failures == 1 && !restarts && !loads && !board_mounts());
    assert(flushes == (unsigned)console_ok);
}

static void replay_boot(void) {
    unsigned before = begins;
    ready(); console_ok = false; stopped();
    assert(saved == 2 && !strcmp(last_phase, "usb-console-init"));
    ready(); init_failure = true; console_ok = false; stopped();
    assert(!saved);
    // Each failed field or commit must stop the current save. The next
    // diagnostic still records the real cause of the failed boot.
    for (unsigned fail = 1; fail <= 5; ++fail) {
        ready(); fail_field = fail; console_ok = false; stopped();
        assert(write_errors == 1 && saved == 1 && !strcmp(last_phase, "usb-console-init"));
    }
    ready(); diagnostics = false; watermark = 2047; inspection = -1; stopped();
    assert(warnings == 1 && !saved);
    ready(); inspection = -1; stopped();
    ready(); confirm_ok = false; stopped(); assert(confirms == 1);
    // A pending app in the main slot must retain rollback eligibility.
    // Halting after confirmation would already have committed that image.
    ready(); recovery_slot = false; stopped(); assert(confirms == 0);
    ready(); recovery_present = false; stopped(); assert(!confirms);
    ready(); recovery.size = 0; stopped(); assert(!confirms);
    ready(); recovery.size = UINT32_MAX; stopped(); assert(!confirms);
    // A valid recovery slot remains available when the main slot cannot
    // be used. No overlapping or overflowing range can reach the writer.
    ready(); layout_ok = false; stopped(); assert(confirms == 1);
    ready(); main_capacity = 0; stopped(); assert(confirms == 1);
    ready(); main_capacity++; stopped(); assert(confirms == 1);
    ready(); main_capacity = UINT32_MAX; stopped(); assert(confirms == 1);
    assert(begins == before && !erases);
    ready(); reset_board(true); stopped();

    // A readable journal exists. Neither corrupt nor inaccessible NVS
    // permits reaching it or touching the main partition.
    for (int result = -2; result <= 2; result++) {
        if (result == 0 || result == 1) continue;
        ready();
        lookup = result;
        coffee_recovery_run();
        assert(confirms == 1 && loads == 1 && failures == 1 && flushes == 1);
        assert(!restarts && !erases && begins == before);
    }
    for (int fault = KV_WRONG_LENGTH; fault <= KV_BAD_CRC; ++fault) {
        ready();
        kv_fault = (enum kv_fault)fault;
        lookup = 1;
        coffee_recovery_run();
        assert(!kv.open && failures == 1 && !erases && begins == before && !restarts);
    }
    kv_fault = KV_OK;
    ready();
    assert(rename(good_path, "offline") == 0);
    coffee_recovery_run();
    assert(failures == 1 && !warnings);
    assert(!strcmp(last_phase, "transaction-step-result"));
    assert(!strcmp(last_error, "transaction step failed (4): file size/stat"));
    assert(!restarts && flushes == 1 && begins == before);
    assert(rename("offline", good_path) == 0);

    ready(); inspection = 0; watermark = 1024;
    coffee_recovery_run();
    assert(!confirms && !failures && !flushes && restarts == 1);
    assert(begins == before + 1 && !erases);
    assert(warnings == 1 && !strcmp(last_phase, "main-selected-for-reboot"));
    uint32_t generation = durable().generation;
    ready(); lookup = 1;
    coffee_recovery_run();
    assert(confirms == 1 && restarts == 1 && !failures && !flushes);
    assert(!warnings && !strcmp(last_phase, "usb-poc-good-main-selected"));
    assert(erases == 1 && begins == before + 1 && durable().generation == generation);
    assert(memcmp(flash + 32 + 65529 + 18, "bbbbbbbb", 8) == 0);
}
