// Exercise the actual publication and service entry points against the
// command ledger. A second owner is already waiting on the same direction.
static int check_claims(void) {
    static const coffee_uart_control_native_error_t expected[] = {
        COFFEE_UART_CONTROL_NATIVE_OK,
        COFFEE_UART_CONTROL_NATIVE_UNSETTLED,
        COFFEE_UART_CONTROL_NATIVE_BUSY,
        COFFEE_UART_CONTROL_NATIVE_STALE_SESSION,
        COFFEE_UART_CONTROL_NATIVE_TX_LOCK,
    };
    for (unsigned service = 0; service < 2; ++service) {
        for (fault = NORMAL; fault <= (service ? REATTACHED : SECOND_TX_BUSY); ++fault) {
            reset_core(service);
            coffee_control_service_request_t request = {};
            coffee_control_plan_t plan = {};
            if (service) {
                const coffee_builtin_signal_descriptor_t *button =
                    coffee_builtin_signal_descriptor(COFFEE_BUILTIN_SIGNAL_BREW_BUTTON);
                request.operation = COFFEE_CONTROL_SERVICE_CLAIM;
                request.owner_id = 3;
                request.lease_ms = 1000;
                request.enabled[1] = true;
                request.masks[1][button->offset] = button->mask;
                fill_control_descriptor(&request.descriptors[1]);
            } else {
                plan.enabled[1] = true;
                fill_control_descriptor(&plan.descriptors[1]);
                if (fault == SECOND_TX_BUSY) plan.enabled[0] = true;
            }
            uint32_t id = 0;
            if (fault == PENDING) {
                coffee_command_receipt_t command = {};
                assert(coffee_command_begin(1, 1, 100, true, false, &id, &command) ==
                       COFFEE_ISSUE_ACCEPTED && id);
                coffee_command_submitted(id, true, &command);
            }
            const uint8_t mask = fault == SECOND_TX_BUSY ? 3 : 2;
            assert(coffee_command_claim(mask, true));
            const uint8_t digest[32] = {1};
            coffee_control_request_receipt_t receipt = {};
            const coffee_uart_control_native_error_t result = service ?
                coffee_uart_control_service_native("service-session", 1, &request, digest, &receipt) :
                coffee_uart_control_publish_native("service-session", 0, 1, &plan, digest, &receipt);
            assert(result == expected[fault]);
            if (fault == NORMAL) {
                assert(receipt.valid && receipt.state == 2 && !receipt.error);
                assert(coffee_control_owned_mask() == mask);
            } else {
                assert(!receipt.valid && !coffee_test_control_ledger(&s_core)->watermark);
            }
            assert(!state_held && !s_control_lock_held && !tx_held[0] && !tx_held[1]);
            // Releasing too much steals our reference. Releasing too little
            // leaves a barrier which blocks the next generated command.
            assert(coffee_command_claim(mask, false));
            assert(!coffee_command_claim(1, false) && !coffee_command_claim(2, false));
            if (id) coffee_command_cancel(1, id);
            assert(coffee_commands_settled(3));
        }
    }
    puts("PASS native claims after settlement, lock and session races");
    return 0;
}
