#pragma once
#include "startup_diagnostics.h"
#include <string>
#include <vector>

// The same boot journal as on the board, with an empty NVS namespace.
// Observe only committed blobs. No callback intercepts a Rust checkpoint.
struct Stage { char name[48]; char status[16]; bool failed; };
static Stage stages[16];
static size_t stage_count;
extern "C" const char coffee_release_payload_id[] =
    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

namespace boot_nvs {
static std::vector<std::string> writes;
static std::string pending;
static bool held, opened;
static uint32_t sequence;
static constexpr uint32_t handle = 53;
static constexpr int missing = 0x1102;

extern "C" void *coffee_diagnostic_create() { return &held; }
extern "C" bool coffee_diagnostic_take(void *mutex) {
    assert(mutex == &held && !held);
    held = true;
    return true;
}
extern "C" void coffee_diagnostic_give(void *mutex) {
    assert(mutex == &held && held && !opened);
    held = false;
}
extern "C" uint64_t coffee_diagnostic_clock() { return now_us(); }
extern "C" uint32_t esp_reset_reason() { return 1; }
extern "C" uint32_t coffee_diagnostic_stack() { return 2304; }
extern "C" void coffee_diagnostic_heap(uint32_t *p) {
    p[0] = 54000;
    p[1] = 50000;
    p[2] = 32768;
    p[3] = 6400000;
}
extern "C" bool coffee_panic_record_candidate_snapshot(const char *, char *, size_t,
                                                       uint32_t *, uint8_t *) {
    abort(); // The installed release is not in a trial.
}
extern "C" int coffee_diagnostic_open(const char *name, uint32_t *out) {
    assert(!strcmp(name, "coffee_startup") && held && !opened);
    opened = true;
    *out = handle;
    return 0;
}
extern "C" bool coffee_diagnostic_missing(int code) { return code == missing; }
extern "C" int nvs_get_u32(uint32_t h, const char *key, uint32_t *) {
    assert(opened && h == handle && !strcmp(key, "sequence") && writes.empty());
    return missing;
}
extern "C" int nvs_get_blob(uint32_t h, const char *key, void *data, size_t *) {
    assert(opened && h == handle && !strcmp(key, "current") && !data && writes.empty());
    return missing;
}
extern "C" int nvs_set_blob(uint32_t h, const char *key, const void *data, size_t length) {
    assert(opened && h == handle && !strcmp(key, "current") && length && length < 1536);
    pending.assign(static_cast<const char *>(data), length);
    return 0;
}
extern "C" int nvs_set_u32(uint32_t h, const char *key, uint32_t value) {
    assert(opened && h == handle && !strcmp(key, "sequence") && !pending.empty());
    sequence = value;
    return 0;
}
// Only unescaped task, stage and status tokens are needed by the storage
// fixtures. The combined replay decodes whole records in the Python runner.
static std::string token(const std::string &key) {
    const auto tag = "\"" + key + "\":\"";
    const auto pos = pending.find(tag);
    assert(pos != std::string::npos);
    const auto start = pos + tag.size();
    return pending.substr(start, pending.find('"', start) - start);
}
extern "C" int nvs_commit(uint32_t h) {
    assert(opened && h == handle && sequence == writes.size() + 1);
    writes.push_back(pending);
    if (token("task") == "storage") {
        assert(stage_count < 16);
        auto &stage = stages[stage_count++];
        const auto name = token("stage"), status = token("stage_status");
        assert(name.size() < sizeof(stage.name) && status.size() < sizeof(stage.status));
        strcpy(stage.name, name.c_str());
        strcpy(stage.status, status.c_str());
        stage.failed = token("error_task") == "storage" && token("error_stage") == name &&
                       !token("error").empty() && status == "degraded";
    }
    return 0;
}
extern "C" void nvs_close(uint32_t h) {
    assert(opened && h == handle);
    opened = false;
    pending.clear();
}
static void output() {
    assert(!held && !opened && !writes.empty());
    for (const auto &record : writes) printf("BOOT %s\n", record.c_str());
}
}
