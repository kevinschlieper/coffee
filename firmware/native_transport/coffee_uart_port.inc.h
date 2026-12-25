#define COFFEE_RX_RING_BYTES 512
#define COFFEE_UART_EVENT_QUEUE COFFEE_PAIR_EVENT_DEPTH
#define COFFEE_RX_FULL_THRESHOLD 1
#define COFFEE_RX_TIMEOUT_SYMBOLS 1
#define COFFEE_COMMAND_QUEUE_DEPTH COFFEE_ISSUE_LIMIT
#define COFFEE_WORKER_QUEUE_SET_DEPTH \
    (COFFEE_UART_EVENT_QUEUE + COFFEE_COMMAND_QUEUE_DEPTH)
#if SOC_UART_SUPPORT_WAKEUP_INT
#define COFFEE_UART_DEFAULT_INTR_MASK \
    (UART_INTR_RXFIFO_FULL | UART_INTR_RXFIFO_TOUT | \
     UART_INTR_RXFIFO_OVF | UART_INTR_BRK_DET | \
     UART_INTR_PARITY_ERR | UART_INTR_WAKEUP)
#else
#define COFFEE_UART_DEFAULT_INTR_MASK \
    (UART_INTR_RXFIFO_FULL | UART_INTR_RXFIFO_TOUT | \
     UART_INTR_RXFIFO_OVF | UART_INTR_BRK_DET | UART_INTR_PARITY_ERR)
#endif
#define COFFEE_UART_EVENT_INTR_MASK \
    (COFFEE_UART_DEFAULT_INTR_MASK | UART_INTR_FRAM_ERR | \
     UART_INTR_CMD_CHAR_DET)

// Platform operations for the sole supervisor. Rust selects the order,
// owns membership and retries and never passes the staging area to a worker.
static int uart_port_setup(unsigned port, const coffee_uart_config_t *config) {
    if (config->id != port) return ESP_ERR_INVALID_ARG;
    uart_config_t uart_config = {
        .baud_rate = config->baudrate,
        .data_bits = config->bits == 5 ? UART_DATA_5_BITS :
            config->bits == 6 ? UART_DATA_6_BITS :
            config->bits == 7 ? UART_DATA_7_BITS : UART_DATA_8_BITS,
        .parity = config->parity < 0 ? UART_PARITY_DISABLE :
            config->parity == 0 ? UART_PARITY_EVEN : UART_PARITY_ODD,
        .stop_bits = config->stop == 1 ? UART_STOP_BITS_1 : UART_STOP_BITS_2,
        .flow_ctrl = UART_HW_FLOWCTRL_DISABLE,
        .rx_flow_ctrl_thresh = 0,
#if SOC_UART_SUPPORT_XTAL_CLK
        .source_clk = UART_SCLK_XTAL,
#else
        .source_clk = UART_SCLK_DEFAULT,
#endif
    };

    return uart_param_config((uart_port_t)port, &uart_config);
}

static int uart_port_enable(unsigned port) {
    // Queue attachment leaves RX interrupts masked. IDF's individual RX
    // threshold setter only writes CONF1 while RXFIFO_FULL is enabled, so
    // apply both thresholds and enable the default mask in one final call.
    const uart_intr_config_t intr_config = {
        .intr_enable_mask = COFFEE_UART_DEFAULT_INTR_MASK,
        .rx_timeout_thresh = COFFEE_RX_TIMEOUT_SYMBOLS,
        .txfifo_empty_intr_thresh = 0,
        .rxfifo_full_thresh = COFFEE_RX_FULL_THRESHOLD,
    };
    return uart_intr_config((uart_port_t)port, &intr_config);
}

bool coffee_uart_pending_rx(unsigned port, uint32_t *out) {
    size_t pending = 0;
    if (port >= COFFEE_TRANSPORT_PORTS ||
        uart_get_buffered_data_len((uart_port_t)port, &pending) != ESP_OK)
        return false;
    *out = pending > UINT32_MAX ? UINT32_MAX : (uint32_t)pending;
    return true;
}

bool coffee_uart_pop_command(void *commands, uint32_t *ticket) {
    coffee_uart_transfer_t command;
    if (xQueueReceive((QueueHandle_t)commands, &command, 0) != pdTRUE)
        return false;
    *ticket = command.id;
    return true;
}

#ifdef ESP_PLATFORM
__attribute__((optimize("no-jump-tables"), noinline, noclone))
#endif
int uart_port_io(uint8_t operation, unsigned port, void *member, void *group,
                 void **output, void *record) {
#ifdef ESP_PLATFORM
    _Static_assert(sizeof(uart_event_t) <= 3 * sizeof(size_t) &&
        _Alignof(uart_event_t) <= _Alignof(size_t), "opaque UART event slot");
#endif
    coffee_uart_config_t config;
    if ((operation == COFFEE_PAIR_SETUP || operation == COFFEE_PAIR_PINS ||
         operation == COFFEE_PAIR_INVERT) && !coffee_uart_port_config(port, &config))
        return ESP_FAIL;
    const uart_port_t id = (uart_port_t)port;
    QueueSetHandle_t set = (QueueSetHandle_t)group;
    QueueHandle_t queue = (QueueHandle_t)member;
    switch (operation) {
    case COFFEE_PAIR_SETUP:
        return uart_port_setup(port, &config);
    case COFFEE_PAIR_ALLOC_COMMANDS:
        *output = xQueueCreate(COFFEE_COMMAND_QUEUE_DEPTH, sizeof(coffee_uart_transfer_t));
        return *output ? ESP_OK : ESP_ERR_NO_MEM;
    case COFFEE_PAIR_ALLOC_SET:
        *output = xQueueCreateSet(COFFEE_WORKER_QUEUE_SET_DEPTH);
        return *output ? ESP_OK : ESP_ERR_NO_MEM;
    case COFFEE_PAIR_ADD_COMMANDS:
    case COFFEE_PAIR_ADD_EVENTS:
        return queue && xQueueAddToSet((QueueSetMemberHandle_t)queue, set) == pdPASS ? ESP_OK : ESP_FAIL;
    case COFFEE_PAIR_INSTALL_DRIVER: {
        QueueHandle_t events = NULL;
        int result = uart_driver_install(id, COFFEE_RX_RING_BYTES, 0,
            COFFEE_UART_EVENT_QUEUE, &events, 0);
        *output = events;
        return result;
    }
    case COFFEE_PAIR_MASK:
        return uart_disable_intr_mask(id, COFFEE_UART_EVENT_INTR_MASK);
    case COFFEE_PAIR_TAKE_EVENT:
        return queue && xQueueReceive(queue, record, 0) == pdTRUE ? ESP_OK : ESP_FAIL;
    case COFFEE_PAIR_EVENTS_EMPTY:
    case COFFEE_PAIR_COMMANDS_EMPTY:
    case COFFEE_PAIR_SET_EMPTY:
        return !queue || !uxQueueMessagesWaiting(queue) ? ESP_OK : ESP_FAIL;
    case COFFEE_PAIR_PINS:
        return uart_set_pin(id, config.tx, config.rx,
                            UART_PIN_NO_CHANGE, UART_PIN_NO_CHANGE);
    case COFFEE_PAIR_INVERT:
        return uart_set_line_inverse(id, (config.invert_rx ? UART_SIGNAL_RXD_INV : 0) |
                                        (config.invert_tx ? UART_SIGNAL_TXD_INV : 0));
    case COFFEE_PAIR_REPLAY:
        return xQueueSend(queue, (const uart_event_t *)record, 0) == pdTRUE ? ESP_OK : ESP_FAIL;
    case COFFEE_PAIR_ENABLE:
        return uart_port_enable(port);
    case COFFEE_PAIR_DISCARD_RX:
        return uart_flush_input(id);
    case COFFEE_PAIR_SELECT_NEXT:
        *output = xQueueSelectFromSet(set, 0);
        return ESP_OK;
    case COFFEE_PAIR_REMOVE_EVENTS:
    case COFFEE_PAIR_REMOVE_COMMANDS:
        return xQueueRemoveFromSet((QueueSetMemberHandle_t)queue, set) == pdPASS ? ESP_OK : ESP_FAIL;
    case COFFEE_PAIR_FREE_SET:
    case COFFEE_PAIR_FREE_COMMANDS:
        vQueueDelete(queue);
        return ESP_OK;
    case COFFEE_PAIR_DELETE_DRIVER:
        return uart_driver_delete(id);
    default:
        return ESP_ERR_INVALID_ARG;
    }
}
