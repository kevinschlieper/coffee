// Platform access for the workspace. Boot installs the immutable profile
// before starting the VM. Read the supervisor and run under the state lock.
bool coffee_workspace_booted(void) { return coffee_uart.supervisor != NULL; }
const char *coffee_workspace_profile(void) { return coffee_uart.profile_revision; }

const char *coffee_workspace_firmware(void) { return COFFEE_FIRMWARE_REVISION; }
const char *coffee_workspace_transport(void) { return COFFEE_TRANSPORT_REVISION; }
