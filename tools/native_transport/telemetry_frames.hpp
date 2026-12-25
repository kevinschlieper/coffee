#pragma once
#include "telemetry_fixture.hpp"
extern "C" {
void coffee_test_readiness(TelemetryState *, uint64_t);
void coffee_test_synchronize(TelemetryState *, uint64_t (*)());
void coffee_test_capture(TelemetryState *, const coffee_capture_record_t *, uint64_t (*)());
void coffee_test_egress(TelemetryState *, const coffee_capture_record_t *, uint64_t (*)());
void coffee_test_feed(TelemetryState *, uint8_t, const uint8_t *, size_t, uint64_t,
                      const coffee_capture_record_t *, uint64_t (*)());
bool coffee_test_gicar(TelemetryState *, const coffee_rx_frame_t *, uint64_t);
void coffee_test_lcc(TelemetryState *, const coffee_rx_frame_t *, uint64_t, uint64_t (*)());
bool coffee_test_steam_button(TelemetryState *, bool, uint64_t);
bool coffee_test_pump_command(TelemetryState *, bool, uint64_t);
bool coffee_test_stale(TelemetryState *, uint64_t);
bool coffee_test_drops(TelemetryState *, uint32_t, uint64_t);
void coffee_test_reset_transport(TelemetryState *, uint64_t);
void coffee_test_boundary(TelemetryState *, uint64_t, const coffee_observation_run_t *);
}
inline bool parse_gicar(TelemetryState *s, coffee_rx_frame_t frame, uint64_t at) {
    return coffee_test_gicar(s, &frame, at);
}
inline void parse_lcc(TelemetryState *s, coffee_rx_frame_t frame, uint64_t at) {
    coffee_test_lcc(s, &frame, at, now_us);
}
inline void feed_gicar(TelemetryState *s, const uint8_t *bytes, size_t n, uint64_t at,
                       const coffee_capture_record_t *record = nullptr) {
    coffee_test_feed(s, COFFEE_RX_GICAR, bytes, n, at, record, now_us);
}
inline void feed_lcc(TelemetryState *s, const uint8_t *bytes, size_t n, uint64_t at,
                     const coffee_capture_record_t *record = nullptr) {
    coffee_test_feed(s, COFFEE_RX_LCC, bytes, n, at, record, now_us);
}
inline void process_telemetry_record(TelemetryState *s, const coffee_capture_record_t &record) {
    coffee_test_capture(s, &record, now_us);
}
inline void process_gicar_egress_record(TelemetryState *s, const coffee_capture_record_t &record) {
    coffee_test_egress(s, &record, now_us);
}
inline void telemetry_cleaning_qualification_advance(TelemetryState *s, uint64_t at, bool drained) {
    coffee_cleaning_expire(&s->cycle, at, drained);
}
extern "C" void coffee_test_live(TelemetryState *, uint64_t (*)());
inline void publish_shot_live_status(TelemetryState *s) {
    coffee_test_live(s, now_us);
}
inline void telemetry_gicar_egress_gap(TelemetryState *s, uint64_t at) {
    coffee_cycle_gap(&s->cycle, &s->brew_input, &s->shot_recorder, at);
}
