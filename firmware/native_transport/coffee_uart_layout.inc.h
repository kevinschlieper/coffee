static bool coffee_display_ui_name_is(mp_obj_t object, const char *expected) {
    if (!mp_obj_is_str(object)) return false;
    size_t length = 0;
    const char *value = mp_obj_str_get_data(object, &length);
    return length == strlen(expected) && memcmp(value, expected, length) == 0;
}

static bool coffee_display_ui_integer(mp_obj_t object, int minimum,
                                      int maximum, int16_t *output) {
    if (object == mp_const_true || object == mp_const_false ||
        !mp_obj_is_small_int(object)) return false;
    mp_int_t value = mp_obj_get_int(object);
    if (value < minimum || value > maximum) return false;
    *output = (int16_t)value;
    return true;
}

static bool coffee_display_ui_u32(mp_obj_t object, int16_t *low,
                                  int16_t *high) {
    if (low == NULL || high == NULL || object == mp_const_true ||
        object == mp_const_false || !mp_obj_is_small_int(object)) return false;
    mp_int_t value = mp_obj_get_int(object);
    if (value < 0 || value > 0x3fffffff) return false;
    uint32_t encoded = (uint32_t)value;
    uint16_t low_bits = (uint16_t)encoded;
    uint16_t high_bits = (uint16_t)(encoded >> 16);
    memcpy(low, &low_bits, sizeof(low_bits));
    memcpy(high, &high_bits, sizeof(high_bits));
    return true;
}

static bool coffee_display_ui_color(mp_obj_t object, uint16_t *output) {
    if (object == mp_const_true || object == mp_const_false) return false;
    if (!mp_obj_is_small_int(object)) {
        return mp_obj_is_exact_type(object, &mp_type_int) &&
            mp_obj_int_sign(object) >= 0 &&
            mp_obj_int_to_bytes_impl(object, false, sizeof(*output), (byte *)output);
    }
    mp_int_t value = mp_obj_get_int(object);
    if (value < 0 || value > 65535) return false;
    *output = (uint16_t)value;
    return true;
}

static bool coffee_display_ui_text(mp_obj_t object, char *output,
                                  size_t capacity) {
    if (!mp_obj_is_str(object)) return false;
    size_t length = 0;
    const char *value = mp_obj_str_get_data(object, &length);
    if (!coffee_display_ui_text_valid(value, length, capacity)) return false;
    memcpy(output, value, length);
    output[length] = '\0';
    return true;
}

static bool coffee_display_ui_graph_bytes(mp_obj_t object, uint8_t *output,
                                         size_t expected_length) {
    if (output == NULL || !mp_obj_is_type(object, &mp_type_bytes))
        return false;
    // Exact bytes have contiguous storage. Decode without calling a
    // potentially raising buffer provider while the parser is reserved.
    size_t length;
    const char *data = mp_obj_str_get_data(object, &length);
    if (length != expected_length) return false;
    memcpy(output, data, expected_length);
    return true;
}

static bool coffee_display_ui_parse_task_graph(
    mp_obj_t *items, size_t length,
    coffee_display_ui_command_t *command,
    coffee_display_ui_graph_t *graph) {
    if (items == NULL || command == NULL || graph == NULL ||
        (length != 7 && length != 8 && length != 11 && length != 13))
        return false;
    int16_t *args = command->args;
    int16_t *graph_args = command->payload.graph_args;
    command->opcode = COFFEE_DISPLAY_UI_TASK_GRAPH;
    if (length == 7) {
        graph_args[0] = graph_args[1] = graph_args[2] =
            graph_args[3] = graph_args[4] = graph_args[5] =
            graph_args[6] = graph_args[7] = 0;
        memset(graph->pressure_trace, 0xfe, sizeof(graph->pressure_trace));
        return coffee_display_ui_graph_bytes(
                   items[1], graph->trace,
                   COFFEE_DISPLAY_UI_GRAPH_TRACE_BYTES) &&
               coffee_display_ui_graph_bytes(
                   items[2], graph->pump_trace,
                   COFFEE_DISPLAY_UI_GRAPH_BINS) &&
               coffee_display_ui_integer(items[3], 0, 15, &args[0]) &&
               coffee_display_ui_integer(items[4], -32768, 1500, &args[1]) &&
               coffee_display_ui_u32(items[5], &args[2], &args[3]) &&
               coffee_display_ui_u32(items[6], &args[4], &args[5]);
    }
    if (!coffee_display_ui_graph_bytes(
            items[1], graph->trace,
            COFFEE_DISPLAY_UI_GRAPH_TRACE_BYTES) ||
        !coffee_display_ui_graph_bytes(
            items[2], graph->pump_trace,
            COFFEE_DISPLAY_UI_GRAPH_BINS) ||
        !coffee_display_ui_graph_bytes(
            items[3], graph->pressure_trace,
            COFFEE_DISPLAY_UI_GRAPH_BINS) ||
        !coffee_display_ui_integer(items[4], 0, 31, &args[0]) ||
        !coffee_display_ui_integer(items[5], -32768, 1500, &args[1]) ||
        !coffee_display_ui_u32(items[6], &args[2], &args[3]) ||
        !coffee_display_ui_u32(items[7], &args[4], &args[5])) return false;
    if (length == 8) {
        graph_args[0] = graph_args[1] = graph_args[2] =
            graph_args[3] = graph_args[4] = graph_args[5] =
            graph_args[6] = graph_args[7] = 0;
        return true;
    }
    if (!coffee_display_ui_u32(items[8], &graph_args[0], &graph_args[1]) ||
        !coffee_display_ui_u32(items[9], &graph_args[2], &graph_args[3]) ||
        !coffee_display_ui_integer(items[10], 0, 1, &graph_args[4]))
        return false;
    if (length == 11) {
        graph_args[5] = graph_args[6] = graph_args[7] = 0;
    } else if (!coffee_display_ui_u32(items[11], &graph_args[5],
                                     &graph_args[6]) ||
               !coffee_display_ui_integer(items[12], 0, 1,
                                          &graph_args[7])) {
        return false;
    }
    const uint32_t bloom_start = (uint16_t)graph_args[0] |
        ((uint32_t)(uint16_t)graph_args[1] << 16);
    const uint32_t bloom_end = (uint16_t)graph_args[2] |
        ((uint32_t)(uint16_t)graph_args[3] << 16);
    return graph_args[4] == 0 || bloom_end > bloom_start;
}

static bool coffee_display_ui_sequence(mp_obj_t object, mp_obj_t **items,
                                       size_t *length) {
    if (mp_obj_is_type(object, &mp_type_list)) {
        mp_obj_list_t *list = MP_OBJ_TO_PTR(object);
        *items = list->items;
        *length = list->len;
        return true;
    }
    if (mp_obj_is_type(object, &mp_type_tuple)) {
        mp_obj_tuple_t *tuple = MP_OBJ_TO_PTR(object);
        *items = tuple->items;
        *length = tuple->len;
        return true;
    }
    return false;
}

static double coffee_ready_number(mp_obj_t value) {
    if (value == mp_const_true || value == mp_const_false ||
        (!mp_obj_is_int(value) && !mp_obj_is_float(value))) return (double)NAN;
    return mp_obj_get_float(value);
}

static void coffee_ready_command(mp_obj_t *commands, const coffee_chart_mark_t *mark) {
    const int kind = mark->op, x = mark->x, y = mark->y, x2 = mark->x2, y2 = mark->y2;
    const uint16_t color = mark->color;
    const char *text = mark->text;
    mp_obj_t items[6];
    size_t length = 0;
    if (kind == COFFEE_CHART_FONT) {
        items[0] = MP_OBJ_NEW_QSTR(MP_QSTR_setFont);
        items[1] = mp_obj_new_str(text, strlen(text));
        length = 2;
    } else if (kind == COFFEE_CHART_COLOR) {
        items[0] = MP_OBJ_NEW_QSTR(MP_QSTR_setTextColor);
        items[1] = mp_obj_new_int(color);
        items[2] = mp_obj_new_int(kDisplayBackground);
        length = 3;
    } else if (kind == COFFEE_CHART_TEXT || kind == COFFEE_CHART_TEXT_RIGHT) {
        items[0] = kind == COFFEE_CHART_TEXT ?
            MP_OBJ_NEW_QSTR(MP_QSTR_drawString) : MP_OBJ_NEW_QSTR(MP_QSTR_drawRightString);
        items[1] = mp_obj_new_str(text, strlen(text));
        items[2] = mp_obj_new_int(x);
        items[3] = mp_obj_new_int(y);
        length = 4;
    } else {
        items[0] = kind == COFFEE_CHART_LINE ?
            MP_OBJ_NEW_QSTR(MP_QSTR_drawLine) : MP_OBJ_NEW_QSTR(MP_QSTR_fillCircle);
        items[1] = mp_obj_new_int(x);
        items[2] = mp_obj_new_int(y);
        items[3] = mp_obj_new_int(x2);
        if (kind == COFFEE_CHART_LINE) items[4] = mp_obj_new_int(y2);
        length = kind == COFFEE_CHART_LINE ? 6 : 5;
        items[length - 1] = mp_obj_new_int(color);
    }
    mp_obj_list_append(*commands, mp_obj_new_list(length, items));
}

static mp_obj_t coffee_uart_display_ready_graph(size_t n_args, const mp_obj_t *args) {
    (void)n_args;
    double temperatures[COFFEE_GRAPH_POINTS], heaters[COFFEE_GRAPH_POINTS];
    size_t counts[2] = {0, 0};
    double *channels[2] = {temperatures, heaters};
    for (size_t channel = 0; channel < 2; ++channel) {
        mp_obj_t *items = NULL;
        size_t length = 0;
        if (!coffee_display_ui_sequence(args[channel], &items, &length)) continue;
        counts[channel] = length > COFFEE_GRAPH_POINTS ? COFFEE_GRAPH_POINTS : length;
        for (size_t i = 0; i < counts[channel]; ++i)
            channels[channel][i] = coffee_ready_number(items[i]);
    }
    int16_t width = 0, height = 0;
    if (!coffee_display_ui_integer(args[3], 240, 320, &width) ||
        !coffee_display_ui_integer(args[4], 240, 320, &height) ||
        !((width == 320 && height == 240) || (width == 240 && height == 320)))
        mp_raise_ValueError(MP_ERROR_TEXT("unsupported ready graph geometry"));
    mp_obj_t commands = mp_obj_new_list(0, NULL);
    const double target = coffee_ready_number(args[2]);
    const coffee_chart_readings_t data = {
        target, 0, temperatures, heaters, NULL, NULL, (uint16_t)counts[0],
        (uint16_t)counts[1], counts[0] || isfinite(target), counts[1] != 0};
    coffee_chart_preview_t *batch = m_new(coffee_chart_preview_t, 1);
    batch->offset = 0;
    do {
        coffee_graph_preview_batch(batch, width, height, &data);
        for (size_t j = 0; j < COFFEE_PREVIEW_BATCH && batch->offset < batch->total; ++j) {
            coffee_ready_command(&commands, &batch->commands[j]);
            ++batch->offset;
        }
    } while (batch->offset < batch->total);
    m_del(coffee_chart_preview_t, batch, 1);
    return commands;
}
static MP_DEFINE_CONST_FUN_OBJ_VAR_BETWEEN(coffee_uart_display_ready_graph_obj,
    5, 5, coffee_uart_display_ready_graph);

static uint8_t coffee_display_ui_field(mp_obj_t name) {
    size_t length;
    const char *text = mp_obj_str_get_data(name, &length);
    return coffee_display_field(text, length);
}

static bool coffee_display_ui_bound_color(mp_obj_t object,
                                          coffee_display_ui_command_t *command) {
    mp_obj_t *items = NULL;
    size_t length = 0;
    if (!coffee_display_ui_sequence(object, &items, &length))
        return coffee_display_ui_color(object, &command->color);
    if ((length != 1 && length != 3) || !mp_obj_is_str(items[0])) return false;
    command->binding = coffee_display_ui_field(items[0]);
    if (length == 1) {
        command->reserved = 1;
        return command->binding != 0;
    }
    return command->binding != 0 &&
        coffee_display_ui_color(items[1], &command->color) &&
        coffee_display_ui_color(items[2], &command->alternate_color);
}

static bool coffee_display_ui_parse_command(mp_obj_t object,
                                            coffee_display_ui_command_t *command,
                                            coffee_display_ui_graph_t *graph) {
    mp_obj_t *items = NULL;
    size_t length = 0;
    memset(command, 0, sizeof(*command));
    if (!coffee_display_ui_sequence(object, &items, &length) || length == 0) {
        return false;
    }
    mp_obj_t name = items[0];
    int16_t *args = command->args;
    if (coffee_display_ui_name_is(name, "when") && length == 3) {
        if (!mp_obj_is_str(items[1]) ||
            (items[2] != mp_const_true && items[2] != mp_const_false)) return false;
        command->opcode = COFFEE_DISPLAY_UI_WHEN;
        command->binding = coffee_display_ui_field(items[1]);
        args[1] = items[2] == mp_const_true;
        return command->binding != 0;
    }
    if (coffee_display_ui_name_is(name, "endWhen") && length == 1) {
        command->opcode = COFFEE_DISPLAY_UI_END_WHEN;
        return true;
    }
    if (coffee_display_ui_name_is(name, "drawReadyGraph") && length == 1) {
        command->opcode = COFFEE_DISPLAY_UI_READY_GRAPH;
        return true;
    }
    if (coffee_display_ui_name_is(name, "drawTemperatureGraph") && length == 1) {
        command->opcode = COFFEE_DISPLAY_UI_TEMPERATURE_GRAPH;
        return true;
    }
    if (coffee_display_ui_name_is(name, "drawLiveGraph") && length == 1) {
        command->opcode = COFFEE_DISPLAY_UI_LIVE_GRAPH;
        return true;
    }
    if (coffee_display_ui_name_is(name, "drawPlan") && length == 1) {
        command->opcode = COFFEE_DISPLAY_UI_PLAN;
        return true;
    }
    if (coffee_display_ui_name_is(name, "drawStatistics") && length == 1) {
        command->opcode = COFFEE_DISPLAY_UI_STATISTICS;
        return true;
    }
    if (coffee_display_ui_name_is(name, "drawValue") && length == 7) {
        if (!mp_obj_is_str(items[1])) return false;
        command->opcode = COFFEE_DISPLAY_UI_TEXT;
        command->binding = coffee_display_ui_field(items[1]);
        if (!command->binding ||
            !coffee_display_ui_text(items[2], command->payload.text,
                                    sizeof(command->payload.text)) ||
            !coffee_display_ui_text(items[3], (char *)&args[2], 8)) return false;
        if (items[6] == mp_const_true) command->opcode = COFFEE_DISPLAY_UI_TEXT_RIGHT;
        else if (items[6] != mp_const_false) return false;
        return coffee_display_ui_integer(items[4], 0, COFFEE_DISPLAY_MAX_WIDTH - 1, &args[0]) &&
            coffee_display_ui_integer(items[5], 0, COFFEE_DISPLAY_MAX_HEIGHT - 1, &args[1]);
    }
    if (coffee_display_ui_name_is(name, "fillScreen") && length == 2) {
        command->opcode = COFFEE_DISPLAY_UI_FILL_SCREEN;
        return coffee_display_ui_color(items[1], &command->color);
    }
    if (coffee_display_ui_name_is(name, "setTextWrap") && length == 2) {
        command->opcode = COFFEE_DISPLAY_UI_TEXT_WRAP;
        if (items[1] != mp_const_true && items[1] != mp_const_false) return false;
        args[0] = items[1] == mp_const_true ? 1 : 0;
        return true;
    }
    if (coffee_display_ui_name_is(name, "setTextColor") && length == 3) {
        command->opcode = COFFEE_DISPLAY_UI_TEXT_COLOR;
        return coffee_display_ui_bound_color(items[1], command) &&
               coffee_display_ui_color(items[2], &command->background_color);
    }
    if (coffee_display_ui_name_is(name, "setFont") && length == 2) {
        command->opcode = COFFEE_DISPLAY_UI_FONT;
        if (!mp_obj_is_str(items[1])) return false;
        size_t font_length = 0;
        const char *font_name = mp_obj_str_get_data(items[1], &font_length);
        uint8_t font = 0;
        if (!coffee_display_ui_font_name(font_name, font_length, &font))
            return false;
        command->font = font;
        return true;
    }
    if (coffee_display_ui_name_is(name, "setTextSize") && length == 2) {
        command->opcode = COFFEE_DISPLAY_UI_TEXT_SIZE;
        float value;
        if (mp_obj_is_float(items[1])) {
            value = (float)mp_obj_get_float(items[1]);
        } else {
            int16_t integer = 0;
            if (!coffee_display_ui_integer(items[1], 1, 4, &integer)) return false;
            value = (float)integer;
        }
        if (!isfinite(value) || value < 0.25f || value > 4.0f) return false;
        args[0] = (int16_t)(value * 1000.0f + 0.5f);
        return true;
    }
    if ((coffee_display_ui_name_is(name, "drawString") ||
         coffee_display_ui_name_is(name, "drawRightString")) && length == 4) {
        command->opcode = coffee_display_ui_name_is(name, "drawString") ?
            COFFEE_DISPLAY_UI_TEXT : COFFEE_DISPLAY_UI_TEXT_RIGHT;
        return coffee_display_ui_text(items[1], command->payload.text,
                   sizeof(command->payload.text)) &&
               coffee_display_ui_integer(items[2], 0,
                   COFFEE_DISPLAY_MAX_WIDTH - 1, &args[0]) &&
               coffee_display_ui_integer(items[3], 0,
                   COFFEE_DISPLAY_MAX_HEIGHT - 1, &args[1]);
    }
    if (length == 6 && (coffee_display_ui_name_is(name, "drawLine") ||
                        coffee_display_ui_name_is(name, "drawSmoothLine"))) {
        command->opcode = COFFEE_DISPLAY_UI_LINE;
        args[4] = coffee_display_ui_name_is(name, "drawSmoothLine");
        return coffee_display_ui_integer(items[1], 0,
                   COFFEE_DISPLAY_MAX_WIDTH - 1, &args[0]) &&
               coffee_display_ui_integer(items[2], 0,
                   COFFEE_DISPLAY_MAX_HEIGHT - 1, &args[1]) &&
               coffee_display_ui_integer(items[3], 0,
                   COFFEE_DISPLAY_MAX_WIDTH - 1, &args[2]) &&
               coffee_display_ui_integer(items[4], 0,
                   COFFEE_DISPLAY_MAX_HEIGHT - 1, &args[3]) &&
               coffee_display_ui_bound_color(items[5], command);
    }
    if ((coffee_display_ui_name_is(name, "drawCircle") ||
         coffee_display_ui_name_is(name, "fillCircle")) && length == 5) {
        command->opcode = coffee_display_ui_name_is(name, "drawCircle") ?
            COFFEE_DISPLAY_UI_CIRCLE : COFFEE_DISPLAY_UI_FILL_CIRCLE;
        return coffee_display_ui_integer(items[1], 0,
                   COFFEE_DISPLAY_MAX_WIDTH - 1, &args[0]) &&
               coffee_display_ui_integer(items[2], 0,
                   COFFEE_DISPLAY_MAX_HEIGHT - 1, &args[1]) &&
               coffee_display_ui_integer(items[3], 0, 32, &args[2]) &&
               coffee_display_ui_bound_color(items[4], command);
    }
    if (coffee_display_ui_name_is(name, "drawArc") && length == 8) {
        command->opcode = COFFEE_DISPLAY_UI_ARC;
        return coffee_display_ui_integer(items[1], 0,
                   COFFEE_DISPLAY_MAX_WIDTH - 1, &args[0]) &&
               coffee_display_ui_integer(items[2], 0,
                   COFFEE_DISPLAY_MAX_HEIGHT - 1, &args[1]) &&
               coffee_display_ui_integer(items[3], 0, 32, &args[2]) &&
               coffee_display_ui_integer(items[4], 0, 32, &args[3]) &&
               coffee_display_ui_integer(items[5], 0, 360, &args[4]) &&
               coffee_display_ui_integer(items[6], 0, 360, &args[5]) &&
               coffee_display_ui_bound_color(items[7], command);
    }
    if (coffee_display_ui_name_is(name, "drawTaskGraph") &&
        (length == 7 || length == 8 || length == 11 || length == 13)) {
        return coffee_display_ui_parse_task_graph(items, length,
                                                  command, graph);
    }
    return false;
}

static int coffee_display_ui_parse_begin(mp_obj_t object, size_t *count, bool *has_graph) {
    *has_graph = false;
    *count = 0;
    coffee_display_ui_command_t *parse_buffer = NULL;
    coffee_display_ui_graph_t *graph_buffer = NULL;
    if (!coffee_layout_parse_begin(&parse_buffer, &graph_buffer)) return -1;

    memset(graph_buffer, 0, sizeof(*graph_buffer));
    mp_obj_t *items = NULL;
    size_t length = 0;
    bool valid = coffee_display_ui_sequence(object, &items, &length) &&
        length > 0 && length <= COFFEE_DISPLAY_UI_MAX_COMMANDS;
    for (size_t i = 0; valid && i < length; ++i) {
        valid = coffee_display_ui_parse_command(
            items[i], &parse_buffer[i], graph_buffer);
    }
    const int graph_seen = valid ? coffee_display_link(parse_buffer, length) : -1;
    if (graph_seen < 0) {
        coffee_layout_parse_end();
        return 0;
    }
    *has_graph = graph_seen != 0;
    *count = length;
    return 1;
}

static bool coffee_display_ui_geometry_generation(
    mp_obj_t object, uint32_t *generation) {
    if (generation == NULL || object == mp_const_true ||
        object == mp_const_false || !mp_obj_is_small_int(object)) return false;
    mp_int_t value = mp_obj_get_int(object);
    if (value < 0 || (uint64_t)value > UINT32_MAX) return false;
    *generation = (uint32_t)value;
    return true;
}

static mp_obj_t coffee_uart_display_ui_validate(size_t n_args,
                                                const mp_obj_t *args) {
    bool has_graph = false;
    size_t count = 0;
    uint32_t geometry_generation = 0;
    if (n_args == 2 && !coffee_display_ui_geometry_generation(
            args[1], &geometry_generation)) return mp_const_false;
    if (coffee_display_ui_parse_begin(args[0], &count, &has_graph) != 1)
        return mp_const_false;
    bool valid = coffee_layout_validate(count, has_graph, geometry_generation);
    return valid ? mp_const_true : mp_const_false;
}
static MP_DEFINE_CONST_FUN_OBJ_VAR_BETWEEN(coffee_uart_display_ui_validate_obj,
                                 1, 2,
                                 coffee_uart_display_ui_validate);

static mp_obj_t coffee_uart_display_ui_publish(size_t n_args,
                                               const mp_obj_t *args) {
    bool has_graph = false;
    size_t count = 0;
    uint32_t geometry_generation = 0;
    if (n_args == 2 && !coffee_display_ui_geometry_generation(
            args[1], &geometry_generation)) return mp_const_false;
    int parsed = coffee_display_ui_parse_begin(args[0], &count, &has_graph);
    if (parsed < 0) return mp_const_false;
    if (parsed == 0) {
        coffee_data_plane_display_ui_error();
        mp_raise_ValueError(MP_ERROR_TEXT("invalid or busy display command list"));
    }
    binding_leave_vm();
    const uint8_t result = coffee_layout_submit(count, has_graph, geometry_generation);
    binding_return_to_vm();
    if (result == COFFEE_LAYOUT_INVALID) {
        coffee_data_plane_display_ui_error();
        mp_raise_ValueError(MP_ERROR_TEXT("display command list is out of bounds"));
    }
    return result == COFFEE_LAYOUT_PUBLISHED ? mp_const_true : mp_const_false;
}
static MP_DEFINE_CONST_FUN_OBJ_VAR_BETWEEN(coffee_uart_display_ui_publish_obj,
                                 1, 2,
                                 coffee_uart_display_ui_publish);
