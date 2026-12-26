#pragma once
#define COFFEE_RADIO_INVALID_STATE 259
#include "bookoo_scale.h"
#include "bookoo_scale_gatt.h"

// The manager only lends buffers for the duration of a call. Radio callbacks
// and UI requests are copied into separate, bounded FreeRTOS queues.
#define COFFEE_RADIO_REQUESTS 4U
#define COFFEE_RADIO_CALLBACKS 16U
#define COFFEE_RADIO_BEGIN 1U
#define COFFEE_RADIO_INIT 2U
#define COFFEE_RADIO_FENCE 3U
#define COFFEE_RADIO_HOST_START 6U
#define COFFEE_RADIO_PARK 8U
#define COFFEE_RADIO_WAIT 10U
#define COFFEE_RADIO_TIMER_WRITE 13U
#define COFFEE_RADIO_REQUEST 14U
#define COFFEE_RADIO_CALLBACK 15U
#define COFFEE_RADIO_CONNECT 16U
#define COFFEE_RADIO_REARM 21U

#define COFFEE_RADIO_TERMINATE 22U
#define COFFEE_RADIO_READBACK 24U
#define COFFEE_RADIO_EXCHANGE_PROBE 25U
#define COFFEE_RADIO_DEQUEUE 32U
#define COFFEE_RADIO_REARM_CALLBACKS 33U
#define COFFEE_RADIO_CLOCK 26U
#define COFFEE_RADIO_SCAN 27U
#define COFFEE_RADIO_ADDRESS 28U
#define COFFEE_RADIO_WRITE_TARE 31U

#define COFFEE_RADIO_RX_SETUP 21U
#define COFFEE_RADIO_RX_PEER 22U
#define COFFEE_RADIO_RX_SERVICE 23U
#define COFFEE_RADIO_RX_CHARACTERISTIC 24U
#define COFFEE_RADIO_RX_DESCRIPTOR 25U
#define COFFEE_RADIO_RX_WRITE 26U
#define COFFEE_RADIO_SUBSCRIBE_WRITE 1U
#define COFFEE_RADIO_TARE_WRITE 2U
#define COFFEE_RADIO_TIMER_RECEIPT 3U
#define COFFEE_RADIO_PROBE_WRITE 4U
#define COFFEE_RADIO_PROBE_DESC 1U

// The request queue and its receipt share owner_mux. Planning a request
// cannot change the prior disposition if the queue rejects the send.
#define COFFEE_TARE_CMD_READ 1U
#define COFFEE_TARE_CMD_PLAN 2U
#define COFFEE_TARE_CMD_ENQUEUED 3U
#define COFFEE_TARE_CMD_SUBMIT 4U
#define COFFEE_TARE_CMD_RECEIPT 5U
#define COFFEE_TARE_CMD_OBSERVE 6U
#define COFFEE_TARE_CMD_LOST 7U
#define COFFEE_TARE_CMD_BUSY 8U

typedef struct {
    uint64_t now_us, received_us;
    uint32_t ticket, generation, sequence;
    int32_t result, weight;
    uint8_t valid, automatic, address_type, address[6];
} coffee_tare_input_t;

typedef struct {
    uint64_t started_us, completed_us, deadline_us;
    uint32_t id, acknowledged, generation, sequence;
    int32_t result;
    uint8_t state, pending, address_type, address[6], payload[6];
} coffee_tare_view_t;

#define COFFEE_RADIO_LINK_BEGIN 1U
#define COFFEE_RADIO_LINK_MTU 2U
#define COFFEE_RADIO_LINK_PEER 3U
#define COFFEE_RADIO_LINK_SERVICE 4U
#define COFFEE_RADIO_LINK_CHARACTERISTIC 5U
#define COFFEE_RADIO_LINK_DESCRIPTOR 6U
#define COFFEE_RADIO_LINK_SUBSCRIBE 7U
#define COFFEE_RADIO_LINK_DISCONNECT 8U
#define COFFEE_RADIO_PROBE_BEGIN 9U
#define COFFEE_RADIO_PROBE_DESCRIPTOR 10U
#define COFFEE_RADIO_PROBE_SUBSCRIBE 11U
#define COFFEE_RADIO_LINK_HOST_RESET 12U
#define COFFEE_RADIO_LINK_SYNC 13U
#define COFFEE_RADIO_LINK_SCAN_COMPLETE 14U
#define COFFEE_RADIO_LINK_DISCOVERY 15U
#define COFFEE_RADIO_LINK_TARE 16U
#define COFFEE_RADIO_LINK_PROBE 17U
#define COFFEE_RADIO_PROBE_MTU_COMPLETE 18U
#define COFFEE_RADIO_LINK_ADVERTISEMENT 19U
#define COFFEE_RADIO_LINK_TERM_FAILURE 20U

typedef struct {
    int32_t timeout;
    int32_t no_memory;
    int32_t invalid_state;
    int32_t invalid_argument;
    int32_t invalid;
    int32_t already;
    int32_t done;
    uint16_t cid;
    uint16_t notify_flag;
    uint16_t write_flag;
} coffee_radio_config_t;

typedef struct {
    uint64_t received_us;
    uint32_t generation;
    uint32_t request_id;
    int32_t status;
    uint16_t connection;
    uint16_t mtu;
    uint16_t uuid;
    uint16_t start;
    uint16_t end;
    uint16_t definition;
    uint16_t value;
    uint16_t source;
    uint16_t properties;
    uint16_t channel;
    uint8_t kind, subkind;
    uint8_t address_type, address[6];
    int8_t rssi;
    uint8_t length;
    uint8_t advertisement[31];
} coffee_radio_link_t;

void coffee_scale_host_sync(void);
void coffee_scale_host_reset(int reason);
void coffee_scale_host_exited(int reason);
bool coffee_scale_host_wait(void);

// Each producer passes a local event. The queue copies it before return.
void coffee_scale_birth(uint16_t connection, uint32_t generation);
void coffee_scale_advertisement(uint32_t generation, uint8_t address_type,
    const uint8_t address[6], int8_t rssi, const uint8_t *data, uint8_t length);
void coffee_scale_queue_callback(coffee_radio_link_t *event);
bool coffee_scale_send_callback(void *queue, const coffee_radio_link_t *event);

typedef struct {
    uint16_t service_start;
    uint16_t service_end;
    uint16_t notify;
    uint16_t notify_definition;
    uint16_t notify_end;
    uint16_t command;
    uint16_t cccd;
    uint16_t command_cccd;
    uint16_t mtu;
} coffee_radio_handles_t;

// Single-consumer FreeRTOS queue. The request id identifies the
// disposition in Rust. No queue item owns a second copy of that state.
typedef struct {
    uint32_t id;
    uint8_t kind;
    uint8_t probe_kind;
    bool automatic;
} coffee_radio_request_t;

typedef struct {
    coffee_radio_config_t config;
    coffee_radio_request_t request;
    coffee_radio_link_t link;
    coffee_radio_handles_t handles;
    uint64_t now_us;
    uint64_t observed_us;
    uint32_t generation;
    uint32_t sequence;
    uint32_t wait_ms;
    int32_t result;
    uint8_t address_type;
    uint8_t address[6];
    bool dial;
    int32_t duration_ms;
    bool filter_duplicates;
    uint8_t terminate_reason;
    uint8_t own_address_type;
    uint8_t payload[6];
} coffee_radio_turn_t;

#ifdef __cplusplus
extern "C" {
#endif
typedef struct {
    uint32_t free_bytes, largest;
} coffee_radio_heap_t;

typedef struct {
    uint32_t before_free, before_largest, after_free, after_largest;
    int32_t result;
    bool attempted, complete;
} nimble_init_memory_t;

typedef struct {
    coffee_radio_heap_t internal, external;
    nimble_init_memory_t nimble;
} coffee_scale_memory_t;

#ifndef __XTENSA__
void coffee_scale_memory_locked(coffee_scale_memory_t *out);
#endif
void coffee_scale_heap(uint8_t kind, coffee_radio_heap_t *out);
void coffee_scale_start(int32_t no_memory);
void coffee_scale_timeout(int32_t error);
int coffee_scale_startup(uint8_t command, coffee_radio_turn_t *turn);
int coffee_scale_service(uint8_t command, coffee_radio_turn_t *turn);
void coffee_scale_lifecycle_enter(void);
void coffee_scale_pipeline_enter(void);
void coffee_scale_pipeline_leave(void);
#ifndef __XTENSA__
void coffee_scale_handles_locked(const coffee_radio_handles_t *handles);
uint16_t coffee_scale_ready_locked(uint64_t received);
uint8_t coffee_scale_gatt_status_locked(coffee_radio_handles_t *handles, uint64_t *ready);
#endif
int32_t coffee_scale_tare_enter(void);
void coffee_scale_leave(void);
#ifndef ESP_PLATFORM
typedef struct {
    int (*startup)(uint8_t, coffee_radio_turn_t *);
    int (*service)(uint8_t, coffee_radio_turn_t *);
    coffee_scale_gatt_ops_t gatt;
} coffee_radio_driver_t;
#endif
void coffee_scale_task(void *argument);
enum { TARE_REFUSED, TARE_FULL, TARE_ACCEPTED, TARE_OFFLINE, TARE_PROBING,
       TARE_PENDING, TARE_NO_PRIOR };
bool coffee_scale_take_request(void *queue, bool peek, coffee_radio_request_t *out);
bool coffee_scale_take_callback(void *queue, coffee_radio_link_t *out);
int coffee_scale_queue_depth(void *queue);
bool coffee_scale_send_request_locked(void *queue, const coffee_radio_request_t *item);
#ifndef __XTENSA__
void coffee_test_scale_enter(void);
void coffee_test_scale_queues(void *events, void *requests);
void *coffee_test_scale_queue(bool callback);
#endif
uint8_t coffee_scale_tare(uint32_t acknowledged, uint32_t *ticket);
uint8_t coffee_scale_probe(uint8_t kind, uint32_t *ticket);
#ifndef __XTENSA__
bool coffee_tare_step(uint8_t, const coffee_tare_input_t *, coffee_tare_view_t *);
#endif
#ifdef __cplusplus
}
#endif
