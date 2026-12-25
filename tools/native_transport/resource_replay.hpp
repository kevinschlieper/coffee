// Real task, actual file operations. Only remap the SD directory,
// PSRAM allocation and the board clock.
#pragma once
#include "resource_history.h"
#include "boot_resources.h"
#include <string>

namespace resource_test {
static std::string current, previous;
constexpr size_t limit = 4U * 1024U * 1024U;
constexpr char row[] = "{\"sample\":1}\n";
constexpr size_t length = sizeof(row) - 1;
static std::string root;
static constexpr char oversized_log[]="capture-20000101T010000Z.jsonl";

static void seed(const std::string &name, const std::string &bytes) {
    FILE *file = fopen(name.c_str(), "wb");
    assert(file && fwrite(bytes.data(), 1, bytes.size(), file) == bytes.size());
    assert(fclose(file) == 0);
}
static std::string read(const std::string &name) {
    FILE *file = fopen(name.c_str(), "rb");
    assert(file && fseek(file, 0, SEEK_END) == 0);
    long n = ftell(file);
    assert(n > 0 && fseek(file, 0, SEEK_SET) == 0);
    std::string bytes(static_cast<size_t>(n), '\0');
    assert(fread(&bytes[0], 1, bytes.size(), file) == bytes.size());
    assert(fclose(file) == 0);
    return bytes;
}

static void start(const char *directory) {
    root=directory;
    current = std::string(directory) + "/" COFFEE_RESOURCE_LOG_CURRENT_NAME;
    previous = std::string(directory) + "/" COFFEE_RESOURCE_LOG_PREVIOUS_NAME;
    assert(coffee_data_plane_started() && pool_blocks == 2 && !check_pool());
    assert(coffee_data_plane_resource_submit(row, length) == 1);
}

static void turn(const coffee_data_plane_status_t &status, unsigned step) {
    switch (step) {
    case 1:
        assert(status.resource_history_errors == 2 && status.resource_history_dropped == 2);
        assert(!strcmp(status.resource_history_error, "storage is unavailable"));
        assert(!status.resource_history_queue_depth);
        break;
    case 5: {
        assert(!status.resource_history_rows);
        seed(current, "{\"sample\":3");
        assert(!status.resource_history_files);
        assert(coffee_data_plane_resource_submit(row, length - 1) == 2);
        std::string oversized(2049, '\n');
        assert(coffee_data_plane_resource_submit(oversized.data(), oversized.size()) == 2);
        char mutable_row[sizeof(row)];
        memcpy(mutable_row, row, sizeof(row));
        assert(coffee_data_plane_resource_submit(mutable_row, length) == 1);
        mutable_row[2] = 'X';
        assert(coffee_data_plane_resource_submit(mutable_row, length) == 1);
        assert(coffee_data_plane_resource_submit(row, length) == 0);
        break;
    }
    case 6:
    case 7:
        // Active pump, then a pending brew request. No SD work yet.
        assert(status.resource_history_queue_depth == 2 && !status.resource_history_rows);
        assert(status.resource_history_queue_high_water == 2 && status.resource_history_dropped == 3);
        assert(read(current) == "{\"sample\":3" && !status.resource_history_files);
        break;
    case 8:
        assert(status.resource_history_rows == 1 && status.resource_history_queue_depth == 1);
        assert(!status.resource_history_error[0] && status.resource_history_state == 1);
        assert(status.resource_history_recovered_tails == 1 && status.resource_history_files == 1);
        assert(read(current) == std::string("{\"sample\":3\n") + row);
        // A real directory is not a valid predecessor. The task must
        // reject this row, retain the previous data and release the loan.
        assert(mkdir(previous.c_str(), 0700) == 0);
        break;
    case 9:
        assert(status.resource_history_rows == 1 && status.resource_history_errors == 3);
        assert(status.resource_history_dropped == 4 && !status.resource_history_queue_depth);
        assert(!strcmp(status.resource_history_error, "resource previous stat failed"));
        assert(read(current) == std::string("{\"sample\":3\n") + row);
        assert(status.resource_history_files == 1 && rmdir(previous.c_str()) == 0);
        seed(current, std::string(limit, 'x'));
        seed(previous, "older resource history\n");
        assert(coffee_data_plane_resource_submit(row, length) == 1);
        assert(coffee_data_plane_resource_submit(row, length) == 1);
        break;
    case 10:
        assert(status.resource_history_files == 2);
        assert(status.resource_history_rows == 2 && status.resource_history_recovered_tails == 2);
        assert(read(previous) == std::string(limit, 'x') + '\n' && read(current) == row);
        // Only the aggregate file limit requires rotation this time.
        seed(current, std::string(limit - length - 1, 'q') + '\n');
        break;
    case 11:
        assert(status.resource_history_rows == 3 && !status.resource_history_error[0]);
        assert(read(previous) == std::string(limit - length - 1, 'q') + '\n');
        assert(read(current) == row);
        assert(coffee_data_plane_resource_submit(std::string(2048, '\n').data(), 2048) == 1);
        break;
    case 12:
        assert(status.resource_history_rows == 4 && !status.resource_history_queue_depth);
        assert(read(current) == row + std::string(2048, '\n'));
        assert(unlink(current.c_str()) == 0 && unlink(previous.c_str()) == 0);
        puts("PASS resource history boot rollback, admission, recovery and rotation");
        break;
    }
}
} // namespace resource_test

extern "C" const char *coffee_host_sd_path(const char *path) {
    using namespace resource_test;
    if (!strcmp(path,kLogDirectory)) return root.c_str();
    assert(!strncmp(path,"/sd/coffee-logs/",sizeof(kLogDirectory)));
    const char *name=path+sizeof(kLogDirectory);
    if (!strcmp(name,COFFEE_RESOURCE_LOG_CURRENT_NAME)) return current.c_str();
    if (!strcmp(name,COFFEE_RESOURCE_LOG_PREVIOUS_NAME)) return previous.c_str();
    static std::string mapped;
    mapped=root + (cold_start && strcmp(name,oversized_log) ? "/missing/" : "/") + name;
    return mapped.c_str();
}
extern "C" int coffee_host_fflush(FILE *file) {
    int result = fflush(file);
    if (!result && !strcmp(storage_status().storage_operation, "log-flush")) ++flushes;
    return result;
}
extern "C" int coffee_host_fsync(int fd) {return fsync(fd);}

// The integrated client uses the production Rust startup transaction.
// The scheduler parks unrelated tasks. Each platform reservation names
// stable storage, with failed task creation returning it for retry.
extern "C" bool replay_storage_available();
extern BrewPumpDecisionScratch *s_brew_pump_decision;
static FakeQueue startup_events;
static unsigned launches;
static bool reserved[COFFEE_BOOT_TELEMETRY + 1];
struct BootHeap { uint32_t free, largest; };
extern "C" void coffee_start_heap(BootHeap *out) { *out = {}; }
static bool capture_mutex;
extern "C" void *coffee_start_capture_lock() { return &capture_mutex; }
static bool ui_mutex;
extern "C" void *coffee_start_ui_lock() { return &ui_mutex; }
extern "C" void *coffee_layout_allocate(size_t size) { return calloc(1, size); }
extern "C" void coffee_test_panel_invalidate();
static bool layout_locked;
extern "C" bool coffee_layout_lock(void *mutex, bool) {
    assert(mutex == &ui_mutex && !layout_locked);
    layout_locked = true;
    return true;
}
extern "C" void coffee_layout_unlock(void *mutex) {
    assert(mutex == &ui_mutex && layout_locked);
    layout_locked = false;
}
// The installed profile must suppress the legacy NVS read entirely.
extern "C" int32_t coffee_start_target() { abort(); }
static bool capture_held;
extern "C" bool coffee_display_capture_lock(void *mutex, uint32_t) {
    assert(mutex == &capture_mutex);
    assert(!capture_held);
    capture_held = true;
    return true;
}
extern "C" void coffee_display_capture_unlock(void *mutex) {
    assert(mutex == &capture_mutex && capture_held);
    capture_held = false;
}
extern "C" void *coffee_start_reserve(uint8_t kind, void *owner, size_t bytes) {
    assert(kind < sizeof(reserved) && !reserved[kind]);
    reserved[kind] = true;
    if (kind == COFFEE_BOOT_JSON) {
        static char json[COFFEE_SHOT_JOB_RESULT_MAX];
        assert(!owner && bytes == sizeof(json));
        return json;
    }
    if (kind == COFFEE_BOOT_EVENTS) {
        startup_events.capacity = 16;
        return &startup_events;
    }
    if (kind == COFFEE_BOOT_OTA) return &pending_update;
    if (kind == COFFEE_BOOT_LOGS) return &queued;
    if (kind == COFFEE_BOOT_JOBS) return sd_requests;
    if (kind == COFFEE_BOOT_CAPTURES) return &inputs;
    if (kind == COFFEE_BOOT_TELEMETRY) return calloc(1, bytes);
    if (kind == COFFEE_BOOT_SHOTS) {
        assert(!owner && bytes == sizeof(storage));
        return &storage;
    }
    if (kind == COFFEE_BOOT_BREW) {
        assert(bytes == sizeof(*s_brew_pump_decision));
        return s_brew_pump_decision;
    }
    return &reserved[kind];
}
extern "C" void coffee_start_release(uint8_t kind, void *handle) {
    assert(handle && reserved[kind] && !coffee_data_plane_started());
    if (kind == COFFEE_BOOT_TELEMETRY) free(handle);
    if (kind == COFFEE_BOOT_JSON) storage.json = nullptr;
    if (kind == COFFEE_BOOT_OTA) {
        assert(!pool_blocks && !coffee_test_storage_pending());
        assert(!coffee_test_bound_events() && !coffee_test_bound_jobs());
        assert(!coffee_test_bound_logs() && !coffee_test_bound_updates());
    }
    reserved[kind] = false;
}
static bool check_pool() {
    return coffee_test_bound_updates() && !coffee_test_telemetry_queue();
}
extern "C" bool coffee_start_storage() {
    assert(coffee_test_bound_updates() == &pending_update);
    assert(coffee_test_bound_logs() == &queued);
    assert(coffee_test_bound_jobs() == sd_requests && !sd_pending);
    assert(coffee_test_bound_events() == &startup_events);
    assert(coffee_test_storage_pending() == &storage && check_pool());
    coffee_data_plane_status_t snapshot = {};
    assert(coffee_data_plane_status(&snapshot));
    if (!launches) {
        assert(snapshot.resource_history_state == 2);
        assert(snapshot.resource_history_errors == 1 && pool_blocks == 0);
    } else {
        assert(pool_blocks == 2);
        if (launches == 1)
            assert(coffee_data_plane_resource_submit(resource_test::row, resource_test::length) == 0);
    }
    ++launches;
    return replay_storage_available();
}
extern "C" void *coffee_start_gate() {
    assert(coffee_test_telemetry_queue() == &inputs && pool_blocks == 2 && launches == 3);
    return &startup_signals;
}
extern "C" bool coffee_start_reader(void *context) {
    assert(!telemetry_worker && context && coffee_test_telemetry_queue() == &inputs);
    telemetry_worker = context;
    replay_start(&telemetry, run_reader, TELEMETRY_TURN);
    return true;
}
extern "C" bool coffee_start_wait(void *handle) {
    assert(handle == &startup_signals && telemetry_waits < startup_signals);
    ++telemetry_waits;
    return true;
}
static bool touch_started, display_started;
extern "C" void *coffee_start_touch() {
    assert(!touch_started);
    touch_started = true;
    return &touch_started;
}
extern "C" bool coffee_start_display() {
    assert(!display_started);
    display_started = true;
    return true;
}
extern "C" void *coffee_start_pump() { return &s_pump; }
