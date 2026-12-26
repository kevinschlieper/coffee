# Machine runtime ownership

The CoreS3 starts eleven distinct Rust task entries on FreeRTOS. Both UART
directions share one entry and take separate leases. The controller
workspace can detach while the workers continue running. The `no_std` library has
no Rust allocator. The platform allocates queues, task stacks, PSRAM
workspaces and driver objects on request.

Before the interpreter starts, the [Rust boot entry](../firmware/rust/transport/profile_adapter.rs)
reserves the profile slot. Only the successful caller asks the [driver](../firmware/native_transport/machine_profile.c)
to read and hash the file. The [profile owner](../firmware/rust/transport/profile.rs)
checks the 4,096-byte limit, both port configurations and four distinct
pins from the board's allowed set. It publishes the ports and revision
together and releases the buffer before
[UART startup](../firmware/rust/transport/lifecycle/startup.rs).
A failed read or decode reopens the slot for retry.
The published profile survives workspace replacement. Rust requests the
control core, event group and locks, then restores capture settings.
It reserves both ports together and makes the pair available before
starting the supervisor. The supervisor may be running when the
creation call returns. Only a failed launch releases the native
reservation. Session cleanup returns the pair to the same supervisor,
so the workspace cannot take a port between retries.

[Rust boot](../firmware/rust/transport/lifecycle/startup_adapter.rs)
retains the supervisor handle only after successful creation. A failed
launch cannot be notified even if FreeRTOS filled the output handle.
The [event group](../firmware/rust/transport/lifecycle/events.rs) survives
retries. The supervisor clears it only after resetting the run. Both
workers observe the start and stop bits, and only the supervisor consumes
the owner notifications.

[Data-plane startup](../firmware/rust/boot.rs) runs on the attaching
thread. Only one caller can enter at a time. Rust binds the queues before
the storage task can run and publishes them to producers only after a
successful launch. If the launch fails, Rust withdraws the history rows
and queue handles. The [startup adapter](../firmware/rust/boot_adapter.rs)
deletes each queue before freeing its backing array.

Rust installs the [control wake latch](../firmware/rust/wake_adapter.rs),
[telemetry milestone](../firmware/rust/recorder/mail_adapter.rs),
[UI mailbox mutex](../firmware/rust/display/mailbox_adapter.rs) and
[capture mutex](../firmware/rust/display/capture_adapter.rs) once. A
failed allocation can be retried without replacing a live handle.

The [storage ports](../firmware/rust/storage/ports_adapter.rs) keep
the event, query, log and update queues private until the worker enters
or its creation returns success. The worker can preempt its creator.
The [worker](../firmware/rust/storage/worker_adapter.rs) takes the
allocation once and splits it into the update slot, log writer, shared
I/O buffer, database status, retry state and query arena. Rust derives
the allocation size from the block type and binds a separate JSON
buffer before launching the task. The driver receives only byte counts.
A failed launch withdraws the allocation before retry. The separate
[telemetry queue](../firmware/rust/recorder/mail_adapter.rs) opens
to producers only after a successful storage launch.

After storage starts, the next phase retains the brew and telemetry
buffers until their respective workers take ownership. The
[brew worker](../firmware/rust/brew/runtime/mail.rs) and telemetry
worker each take their allocation once. A failed gate,
reader or display launch leaves the next attempt at that phase. A touch
failure leaves input unavailable. A failed pump launch is recorded by the
pump owner. Neither failure repeats the storage or telemetry launch.

Before storage publication, Rust installs the temperature targets and
initial recipe, marks readings unavailable until data arrives and sets
the queue capacity. A workspace reattach preserves those live values.

The [brew observations](../firmware/rust/brew/observations.rs) carry the
machine power timestamp alongside the sensor input. The preheat worker
reads both from a single locked projection. A cold start clears both.

The [pump command owner](../firmware/rust/pump/state/commands.rs)
admits interface changes, manual overrides, resets, stop requests and
calibration updates. It copies selected and active recipes independently.
It releases the publication lock before waking the worker or preempting
startup priming under the control lock. The workspace and brew worker
both use that owner. The driver supplies time, lock and wake operations.

The [pump worker](../firmware/rust/pump/port/worker.rs) reads the target
again after the inter-command delay. It sends a detached percentage,
then records the physical acknowledgement under the publication lock.
A new target can arrive during the write. If the percentage changed,
the owner keeps the new target pending. The [receipt owner](../firmware/rust/pump/state/receipts.rs)
also checks the idle generation and shot state when issuing an interface
switch. The driver receives only the hardware operation. Calibration
uses separate optional frequency and level readings, so a missing
reading cannot be mistaken for an observed zero.

[Pump startup](../firmware/rust/pump/state/startup.rs) initializes the drive
once and remembers an idle transition even if the worker has no handle yet.
When the handle arrives, a pending shot, reset or safe idle state requests
a wake. A failed task creation leaves the drive unavailable. The worker
takes the current shot, override and input snapshot under the publication
lock and reads the clock after releasing it to check freshness.

The [scale manager](../firmware/rust/scale/manager.rs) checks the startup
deadline between NimBLE initialization and host creation. If the timer
expires while a driver call runs, the late result cannot restart the
failed session. The [lifecycle owner](../firmware/rust/scale/lifecycle.rs)
keeps the stage, pending connection generation and retry deadline under
one lock. The [adapter](../firmware/rust/scale/lifecycle_adapter.rs)
copies the status for the workspace and releases the borrow before the
next platform operation.

The [lifecycle](../firmware/rust/scale/lifecycle.rs) stores the dialed
address separately from the remembered device. Only a successful completion
for the current generation can attach a peer. Disconnect clears that peer
while preserving the saved device for reconnects.

The [notification ring](../firmware/rust/scale/handoff.rs) is private
Rust storage. A full ring retains older samples. The manager detaches
the loss interval once under the pipeline lock. Separately, a missed
critical callback signals recovery and records a time interval under
the BLE owner lock. Consuming the recovery signal leaves the interval
available for the shot record. Advertisement drops do not trigger recovery.

The [callback handler](../firmware/rust/scale/manager/callback.rs)
checks the handle, generation and disconnect fence against a detached
snapshot before routing negotiation, discovery, subscription, timer
and tare completions. A peer MTU also needs matching ATT channel and
size evidence. Timer and tare writes recheck the link under the owner
lock before publishing a receipt. The [link replay](../tools/native_transport/test_scale_link.c)
delivers raw callbacks, including a reused handle and an old generation.

[Discovery](../firmware/rust/scale/lifecycle/discovery.rs) keeps up to
eight candidates and the saved device. The scan callback carries the
generation assigned when NimBLE started the scan. A late advertisement
or completion cannot update a later scan. An automatic scan connects
only after completion and requires both address type and bytes to match.
A manual scan leaves the list available for selection.

The workspace reserves one scan or selection under the owner lock.
A full queue releases that reservation and preserves the previous device.
A disconnect can resume a request waiting for termination, while a
request still in the queue stays there until the manager consumes it.
The [Rust manager](../firmware/rust/scale/manager/link.rs) handles host
synchronization, scan duration and generation, the local address type,
device selection and connection attempts. It distinguishes a rejected
dial from a later failure callback and ignores stale completions.
[Discovery](../firmware/rust/scale/gatt.rs) publishes each phase before
calling NimBLE. Once subscribed, the manager records stream readiness
before requesting diagnostic readback. Timer expiry cancels the command
and requests termination once for the matching connection. The manager
releases the lock before calling NimBLE or the recorder.

The [connection owner](../firmware/rust/scale/lifecycle/link.rs) keeps
the live reading, handle, generation, disconnect and termination flags,
GATT phase, characteristic handles and stream timestamp together. Handle
zero is valid. A matching disconnect fences publication before queue
delivery. A late callback for an earlier generation cannot detach a new
connection using the same handle. The owner chooses when to terminate,
wait or retry. It derives the timer's readiness from the same link under
the BLE lock. [Connection replay](../tools/native_transport/test_scale_discovery.c)
covers handle reuse, stale callbacks, cleared GATT state and capped retries.
The link keeps early ATT MTU evidence through a matching connection.
Duplicate events preserve the original timestamp. Disconnect fencing
clears the evidence before the handle can be reused.

The [probe owner](../firmware/rust/scale/probe.rs) keeps the last result,
MTU and descriptor snapshots. The [Rust client](../firmware/rust/scale/client.rs) holds the owner lock through
request validation and nonblocking queue submission. Only a successful
enqueue commits the new ID. A pending probe interrupted by disconnect
becomes unknown and requires another explicit request. Late completions
must match the pending request, handle and generation.

A subscription admits a single diagnostic descriptor read. The driver
copies at most two bytes and reports the full length. Rust keeps the
first matching value or failure and ignores the trailing empty callback.
A read in progress also blocks a conflicting tare or diagnostic probe.

The [timer observer](../firmware/rust/scale/timer/phase.rs) matches the
recorded shot, lifecycle epoch and pump ID. After a qualified native
start, an empty pump snapshot cannot decide whether to skip preinfusion.
The observer waits for the matching drive. It reads the completed shot
when the live slot is idle and submits the machine end once. The Rust
radio client admits these boundaries directly after telemetry releases
the publication lock.

The [timer adapter](../firmware/rust/scale/timer_adapter.rs) holds the
brew timer and its eight-event queue in Rust. The manager drains events
and prepares a write in one critical section. A queued end can cancel
an unsent start. Manual and automatic tare commands share the same
[admission rule](../firmware/rust/scale/tare.rs). A full queue preserves
the previous disposition. The manager releases the lock before reporting
submission and sending the six command bytes to NimBLE. It selects the
next wake from retry, verification, timer, MTU and diagnostic deadlines. The
[timer replay](../tools/test_bookoo_scale_timer.c) fills the queue before
machine end, rejects stale disconnects and checks that a timed-out write
cannot be completed by a late receipt.

The [ATT trace](../firmware/rust/scale/trace.rs) owns capture IDs,
deadlines, connection identity and the cursor for each detached page.
The [capture owner](../firmware/rust/scale/capture.rs) requests zeroed
PSRAM outside the radio lock. Rust
reserves a slot under the lock and lends only that packet's payload
to the NimBLE copy. A writer prevents rearming even after a stop.
The [packet replay](../tools/test_bookoo_att_trace.c) checks allocation
retry, truncation, expiry, full buffers, late completions and page
visibility before and after the write result arrives.

The [notification counters](../firmware/rust/scale/lifecycle/notification.rs)
survive reconnects. Rust checks the generation, handle, characteristic and
buffer before accepting data. It records copy and queue failures separately.
NimBLE copies the packet after dropping the owner lock.

[Brew startup](../firmware/rust/brew/runtime/mail.rs) admits one
launcher at a time. Rust acquires the event batch, management mutex
and worker in order. A failure releases only the resources acquired
on that attempt. FreeRTOS may run the worker before creation returns.
Completing startup preserves any status the worker already published.
The [workspace](../firmware/rust/client/workspace.rs) uses a static
reset command. A zero wait still probes the receipt once. A timeout
leaves the request with the worker until it completes.

[Brew commands](../firmware/rust/brew/runtime/mail.rs) carry a client epoch.
Revocation fences a delayed arm command. The [UART receipt ring](../firmware/rust/transport/receipts.rs)
reserves the ID before unlocking for submission and accepts only the first
terminal receipt, including a completion before the submitter returns.
The same owner tracks outstanding submissions, queued commands, the
active ticket on each port and overlapping control claims. A returning
submitter retains its slot across a client change until it acknowledges
the handoff. The next client cannot read the previous result.

The [UART supervisor](../firmware/rust/transport/lifecycle/port.rs) allocates
the start and completion semaphores before spawning each worker. If
creation fails, it frees the semaphores it allocated. A parked worker
waits for its next grant across session cleanup. A timed-out join keeps the grant
and both queues intact. The [run owner](../firmware/rust/transport/run.rs)
publishes the supervisor phase and worker mask. Command admission checks
the phase, generation and worker lease under the queue handle lock.

The [control buffer adapter](../firmware/rust/control/buffer_adapter.rs)
initializes the native core, plans and polls directly in their destination
slots. The [wire decoder](../firmware/rust/control/wire.rs) works on bounded
slices and cannot retain the caller's input.

The [control core](../firmware/rust/control/mod.rs) derives both UART
routes while it still holds the control lock. Rust publishes them together
under the shorter state lock. Startup priming can inspect the reply port
without claiming its output. Each [directional worker](../firmware/rust/transport/worker.rs)
checks ownership when it takes a ticket and again after priming cleanup.
During continuous input, it checks the queue after every forwarded chunk.
On shutdown it waits for submissions and cancels queued commands before
giving the driver back.

The [supervisor](../firmware/rust/transport/lifecycle/port.rs)
tracks command and event membership separately for each port. It
masks interrupts and retains up to eight events across nine attempts
to join the queue set. It replays them in order before enabling the
configured receive thresholds. A failed install never publishes the
event handle returned on the error path. Shutdown waits for submitters,
cancels queued commands and retries a raced removal up to four times
per cleanup pass. A retry preserves each successful removal and avoids
counting flushed input twice. The [Rust queue owner](../firmware/rust/transport/lifecycle/queues_adapter.rs)
retains the FreeRTOS handles and the eight temporary records. Each worker
snapshots its handles after accepting a grant. The [driver](../firmware/native_transport/coffee_uart_port.inc.h)
receives only the selected handles and a single staging slot.
The [lease owner](../firmware/rust/transport/lifecycle/lease_adapter.rs)
keeps the start and completion gates across restarts. The [transmit
owner](../firmware/rust/transport/tx_adapter.rs) shares each permanent
port mutex between the worker, control and drain paths. Drain charges time
spent acquiring the mutex to the same deadline, including tick wrap.

The [receive path](../firmware/rust/transport/worker/input.rs) forwards
stock bytes in order, flushes them before a control frame and rechecks
steam mode before authorizing an edit. A queued injection consumes the
completed frame's boundary ID. Its receipt uses the actual FIFO count.
The worker reuses the event buffer only after publishing completion.
Expiry and shutdown share the same service path. A partial pump-off
cancels the waiting command and leaves cleanup pending for retry.

[Submission](../firmware/rust/transport/submit.rs) preempts startup
priming under the control lock and wakes the pump after unlocking.
Rust reserves a ticket with the worker and queue snapshot under the
state lock. The queue copies the bytes after the lock is released.
[Transmission](../firmware/rust/transport/worker/transmit.rs) takes
the target lock before checking authority. Rust handles short writes
and records the number of bytes accepted before unlocking. A lock
timeout records zero accepted bytes. The driver reports FIFO progress
and supplies the clock. The [run counters](../firmware/rust/transport/traffic.rs)
track bytes, errors, loss, worker stack margins and receive-to-FIFO
latency. Both workers update them under the UART state lock. The
binding copies one snapshot before building the Python result.

The [UART run](../firmware/rust/transport/run.rs) owns the generation,
startup phase and first worker fault. A stop cancels a pending start.
Only the next supervisor attempt clears the fault and resets the counters.
The [handoff](../firmware/rust/client/workspace.rs) invalidates stop input
before revoking control. Rust copies the active session under the control
mutex, releases it while brew unwinds and checks the session again
before closing it. The worker wake follows receipt synchronization.

The [UART adapter](../firmware/rust/transport/run_adapter.rs) takes a
single snapshot of lifecycle, fault and traffic before the VM constructs
a reply. The [workspace owner](../firmware/rust/client/workspace.rs) checks the
client and profile on retry. It fences a stop by withdrawing the active
generation in the same critical section as the phase check.
The [supervisor](../firmware/rust/transport/lifecycle/supervisor.rs) grants
neither worker a lease on a failed reset. The [port owner](../firmware/rust/transport/lifecycle/port.rs)
retires outstanding tickets before driver removal and counts discarded
input only after a successful flush.

A workspace can attach while a UART retry is in progress. The supervisor
and workspace check one another under the state lock. Neither holds it
while publishing the clock and capture cutoff. The [observation cache](../firmware/rust/brew/observations.rs)
rejects an older handoff before it can erase a live snapshot. Serial
comparison assumes fewer than 2³¹ UART generations elapse during one
handoff. A new workspace on the same run gets a fresh epoch. Reads check
the run before and after the data-plane copy.

[Client admission and revocation](../firmware/rust/client/workspace.rs)
run on the calling thread. The binding supplies fixed-size workspace
and profile IDs. Rust reserves the client, restores capture, binds the
identity and checks the committed UART generation while publishing the
installed client. A failed data start withdraws the identity and cancels
stop input. A missing brew worker still allows a data-only workspace.
The binding logs a task creation failure once, after cleanup and
attachment.

Detach withdraws authority before revocation or any blocking reset.
A reset timeout leaves replacement disabled and preserves the request
ledger. After reset succeeds or brew reports that it is unavailable,
Rust releases pump control, waits for pending transmissions, clears
control under its mutex and retires receipts under the UART state lock.
The UART run and any partially forwarded stock frame survive detach.

Rust owns the current client and remembers the last control session ID
after the VM detaches. [Control admission](../firmware/rust/control/admission.rs)
checks the identity fields, generation and lease before replacing the
request ledger. The open and the ledger change share one lock. A rejected
open preserves the current session's receipts.

[Control requests](../firmware/rust/control/requests.rs) reserve the
affected directions and let pending transmissions settle outside the
control mutex. Rust takes the transmit locks, rechecks the session and
commits the [receipt](../firmware/rust/control/ledger.rs). A matching
retry returns the stored result. Reusing the ID with different content
or retrying an evicted ID cannot repeat a command. A failed second lock
releases the first one. A rejected automatic stop cancels its button
program before the next frame can select it. Cleaning cancels a pending
stop through the same owner.

The [startup prime](../firmware/rust/control/prime_lease.rs) also checks
the active run after settlement. Its timeout and release belong to the
admitted generation. Preinfusion uses the production service claim and
rechecks the shot before publishing the result.

The [machine identity](../firmware/rust/identity.rs) stores fixed copies
of the runtime ID and three revisions. Replacing the runtime cancels its
queued display wake, invalidates the learning state and resets the pump
model under the same lock. The binding wakes the pump worker after
releasing it. Updating metadata for the same runtime preserves its wake
and model. The recorder pins identity and recipe together at shot start.
The log writer takes a separate copy before encoding each record.

## Where to follow a request

| Area and Rust entry | What that task decides | What crosses the platform boundary |
| --- | --- | --- |
| [UART supervisor](../firmware/rust/transport/lifecycle/supervisor.rs) and [workers](../firmware/rust/transport/worker.rs) | Session lifecycle, worker leases, forwarding, capture, command selection and cancellation | FIFO, pin routing, driver installation, task notifications and queue operations |
| [Brew](../firmware/rust/brew/runtime.rs) | Command order, cycle, thermal prediction, recipes, [heater and valve ownership](../firmware/rust/control/brew.rs), duty, stop and [pump decisions](../firmware/rust/pump/state/decision.rs) | Lock and clock operations, shared observations, queue delivery and wakeups |
| [Pump](../firmware/rust/pump/port.rs) | Bus and device lifetime, startup, interface choice, calibration, retries, pressure, dimmer transfers and [flow capture](../firmware/rust/pump/state/capture.rs) | [IDF operations](../firmware/native_transport/pump_port_idf.hpp), UART handoff, PSRAM allocation and NVS reads and writes |
| [Scale](../firmware/rust/scale/manager.rs) | [Startup and reconnects](../firmware/rust/scale/lifecycle.rs), [device selection](../firmware/rust/scale/lifecycle/discovery.rs), notification ring, loss accounting, request and callback batches, [GATT](../firmware/rust/scale/gatt.rs), sampling, timer, tare, deadlines and [live publication](../firmware/rust/scale/publication.rs) | NimBLE host and callbacks, diagnostic probes and event delivery |
| [Telemetry](../firmware/rust/recorder/worker.rs) | [Frame assembly](../firmware/rust/ingress.rs), [cleaning](../firmware/rust/recorder/cleaning.rs), [shot timer](../firmware/rust/recorder/cycle.rs), [sensor handoffs](../firmware/rust/recorder/handoff.rs), [snapshot generation](../firmware/rust/recorder/projection.rs), [heater history](../firmware/rust/meter.rs), [queue admission and loss tracking](../firmware/rust/recorder/queue.rs), [shot records](../firmware/rust/recorder.rs) and summaries | Queue operations, lock acquisition, clock reads and stack sampling |
| [Storage](../firmware/rust/storage/task.rs) | [SD card lifetime](../firmware/rust/storage/media.rs), [health](../firmware/rust/storage/health.rs), [capture logs](../firmware/rust/storage/logs.rs), [resource history](../firmware/rust/storage/resources.rs), database scheduling, [SQLite lifetime and transactions](../firmware/rust/storage/database.rs), [schema upgrades](../firmware/rust/storage/schema.rs), bounded batches, [delivery and recovery](../firmware/rust/storage/delivery.rs), [event admission](../firmware/rust/storage/admission.rs), [staged writes and finalization](../firmware/rust/storage/admission/execution.rs), [workspace queries](../firmware/rust/storage/query.rs), [job receipts](../firmware/rust/jobs/receipts.rs), retries and deferred flush | SQLite and VFS calls, file I/O, network upload and OTA operations |
| [Upload receiver](../firmware/rust/ota/stream.rs) | Queue and buffer lifetime, receiver start and join, block leases, prefix, byte count, deadline, cancellation and terminal receipt | Socket I/O, PSRAM, task and queue operations |
| [Boot watchdog](../firmware/rust/ota/watch.rs) | Trial latch, candidate state checks, elapsed time and timeout action | Partition state, clock, panic record and restart |
| [Display](../firmware/rust/display/worker.rs) and [touch](../firmware/rust/display/touch.rs) | Wake, rotation, touch history and gestures, panel counters, frame admission, [model and navigation](../firmware/rust/display/projection.rs), [UI publication](../firmware/rust/display/mailbox.rs), [screenshots](../firmware/rust/display/capture.rs), layout, bindings, [drawing commands](../firmware/rust/display/canvas.rs), graphs, OTA overlay and shot sound | PSRAM allocation, M5 canvas primitives, panel, touch and audio hardware |

The [wake latch](../firmware/rust/wake.rs) combines control, UI and
learning events until the client consumes them. Scale changes wake the
client during a machine shot or its tail. The [scale publisher](../firmware/rust/scale/publication.rs)
checks readiness, the disconnect fence and the connection generation under
the radio lock. It compares detached snapshots and signals after release.
The [tare state](../firmware/rust/scale/tare/adapter.rs) is private to
Rust. Admission, write receipts and verification use the same radio
lock. A newer zero-weight sample must match the receipt generation.
The platform supplies the timeout code and cannot retain a pointer
to the pending command. A completed fit records its
learning bit under the data-plane lock and signals after release. The
adapter only reads the phase, checks semaphore availability and performs
the wait or signal. The combined replay uses the same latch, including
an immediate client read when a query completes.

[OTA](../firmware/rust/ota.rs) runs on the storage task. Its
[consumer](../firmware/rust/ota/update_adapter/slot.rs) keeps the active
writer, command descriptor and [digest context](../firmware/rust/ota/digest_adapter.rs)
in one 448-byte PSRAM slot. Each turn takes at most one command.
The writer keeps its open file, hash and release scanner across turns.
Only the bytes actually received are lent to a write or hash operation.
Finishing or cancelling the transfer retires the digest before the
worker can reuse that memory for readback. The [main image owner](../firmware/rust/ota/main_image.rs)
checks the running partition, installed layout, release bounds and
rollback state. An untracked image cannot be confirmed as a dual-slot
trial. On mount,
[the Rust owner](../firmware/rust/ota/usb/authority.rs) publishes the NVS
record and recovery diagnostics together. Only explicit absence permits
the [SD journal](../firmware/rust/ota/journal.rs) to take over.
The [record reader](../firmware/rust/ota/usb/nvs.rs) checks type, size
and checksum. Losing a record after its size was read counts as a failed
read. The [file protocol](../firmware/rust/ota/media.rs) checks both
journal copies, exact lengths and checksums, then verifies each new
generation by reopening the file after sync. Recovery uses the same code.
At startup, [trial admission](../firmware/rust/ota/usb/trial.rs) checks
the running release before attaching candidate identity to a crash.
The [watchdog](../firmware/rust/ota/watch.rs) starts a separate deadline
for a pending image. Once armed, it requires a positive valid state.
A failed state read leaves the deadline running. A failed launch or
missed deadline initiates restart after the diagnostic call returns,
even if the timeout record could not be saved. A deliberate hold
requires the watchdog to have been armed at startup. The update worker
uses the same boot clock for its health interval, including at rollover.
The [dual-slot installer](../firmware/rust/ota/usb/install.rs) rechecks
the queued generation, digest and embedded release before boot selection.

The [recovery entry](../firmware/rust/ota/recovery.rs) checks the running
address against the recovery partition before confirming a pending boot.
Recovery can remain bootable when the main partition is missing.
A [partition handle](../firmware/rust/ota/partition_adapter.rs) requires
a nonempty main range disjoint from recovery. It carries the capacity
through the selected recovery path.
The open SD writer borrows it exclusively until finalization or abort.
Slot recovery checks the complete sector range before opening the file.
Both paths borrow the same preallocated [digest workspace](../firmware/rust/ota/digest_adapter.rs)
and release it on failure, including a failed start. [Board setup](../firmware/rust/ota/board.rs) programs the
rails and verifies LCD release before mounting the SD card. A single
[diagnostic session](../firmware/rust/ota/report.rs) follows the boot
through both transfer paths. It preserves the failure phase and warns
once below 2,048 free stack bytes. Rust prepares the retained record
before initializing NVS. A session owns its namespace, commits only
after writing all four diagnostic fields and closes the handle on exit.
Failure to save diagnostics does not block recovery.
Only a missing update authority permits the SD path.

[Dual-slot rollback](../firmware/rust/ota/usb/recover.rs) commits intent
before erasing the main partition. The [transfer](../firmware/rust/ota/usb/flash.rs)
hashes only image bytes and pads the final flash write. A failed
candidate write or boot selection follows the same rollback path as a
reset while pending.

[SD recovery](../firmware/rust/ota/sd.rs) borrows the same 16 KiB block.
The [image verifier](../firmware/rust/ota/image.rs) checks segment bounds,
checksum, appended hash, journal digest and embedded release in one pass.
An unfinished OTA handle aborts on drop. Finalization consumes it even on
error. The transaction verifies the partition before selecting it for boot.

## Lifetime rules

- The [control owner](../firmware/rust/control/storage_adapter.rs) retains
  one PSRAM allocation and a fixed ledger in internal RAM. Only Rust can
  borrow them. Detaching a workspace revokes its authority. Closing the
  session preserves partially received stock frames. Workers return their
  lease and park between sessions.
- [Brew control](../firmware/rust/control/brew.rs) acquires and renews
  the heater, pump, valve and button leases. A renewal must still match
  the claim token after a concurrent release and reacquisition by the
  same owner. The [program](../firmware/rust/control/program.rs) carries
  the active window and cleaning handoff.
- [Status reads](../firmware/rust/storage/status_adapter.rs) sample the UART
  history and shot queue before taking the data-plane lock. The recipe
  request, storage health, log catalog, resource and telemetry counters
  are copied during one critical section. The clock and telemetry queue
  depth are sampled afterwards. Display staleness follows availability,
  so an unchanged layout can remain visible across a client restart.
- [Diagnostic history](../firmware/rust/transport/capture/history.rs)
  assigns a sequence to every accepted UART record under the capture
  lock. The storage worker can drain the raw history across client and
  UART restarts. Enabling logging allocates one 9,736-byte PSRAM ring.
  Configuration is published after the NVS commit. Disabling discards
  queued records and retains the allocation, peak and loss count.
  A full ring drops only the diagnostic copy. The producer releases
  the capture lock before it updates activity or sends to telemetry.
- [UART capture](../firmware/rust/inbox.rs) records the observation time under
  the data-plane lock before trying the telemetry queue. A nonempty
  frame counts as activity even if the queue is full or absent. The
  display, status reader, update admission and activation all read that
  same time. Forwarding before subscription does not count as a dropped
  record. Once subscribed, a refused send counts once.
- [Event subscriptions](../firmware/rust/transport/capture/subscription.rs)
  retain the cursor, gaps and edge baseline. The binding converts a
  detached record into a VM object after the borrow ends.
- The [machine publication](../firmware/rust/machine_adapter.rs) owns
  the pump, recipe book, live observations, status and snapshot. Its
  lifetime spans VM restarts. A guard grants access under the existing
  data-plane lock. The [live and thermal commit](../firmware/rust/brew/publication.rs)
  updates the shared observations and shot counters there. Readers
  receive detached values. Only the single-threaded host fixtures
  can seed the underlying storage directly.
- The [recipe owner](../firmware/rust/brew/recipes.rs) separates what the
  user selected from the program pinned at request time and the recording
  that is still live. Each [stage calculation](../firmware/rust/brew/profile/stages.rs)
  shares one immutable calibration across flow prediction, pressure
  tracking and pump drive selection. [Brew delivery](../firmware/rust/brew/recipes/delivery.rs)
  reserves a stop and snapshots pump progress under the owner lock.
  It releases the lock before sending. A reserved stop survives a full
  queue. A duplicate cannot enqueue another one while it is pending.
  The [recorder](../firmware/rust/recorder/cycle/events.rs) checks the
  request ID and execution timestamp before taking the shot timer.
  Recovering an earlier stop leaves the next request intact. The recorder
  keeps detached events in its task's PSRAM while flushing scale readings.
  [Shot creation](../firmware/rust/recorder/start.rs) pins the recipe
  and metadata together, reads the clock outside the lock and leaves
  the UTC date unset when the clock is unavailable.
- Brew services at most one command before the next cycle. The
  [pump owner](../firmware/rust/pump/state/owner.rs) keeps the drive,
  model, learning history, fit and generation together. Its
  candidate borrows one exclusive workspace. Preparation and publication
  hold separate short locks. Calculation runs between them. Publication
  checks shot identity, request, observations, generations, revisions and
  override state again, preserving concurrent edits and acknowledgments.
  The [decision](../firmware/rust/pump/state/decision.rs) borrows its
  model and inputs for that calculation. The [learner](../firmware/rust/pump/learn.rs)
  checks the time window against the same shot before updating the fit.
  The [preinfusion controller](../firmware/rust/brew/preinfusion.rs)
  handles pressure, bloom deadlines and stop failure on that same
  candidate. The C comparison entry points exist only on the host.
  The same owner admits an [automatic stop](../firmware/rust/pump/state/stop.rs)
  against the current shot, run and epoch. It rejects manual changes while
  the stop is pending. A fresh stock frame after admission must show both
  pump and valve off before the stop can complete.
- The [observation owner](../firmware/rust/brew/observations.rs) records
  the first publication time for each scale sample. A stopped input run
  cannot publish over its replacement. Active decisions recheck pressure
  and scale data. Closing decisions still check shot identity, controls
  and stop authority but can tolerate newer sensor samples.
- The [Port A adapter](../firmware/rust/pump/port_adapter.rs) owns separate
  bus, ADC and dimmer handles. The [worker](../firmware/rust/pump/port.rs)
  calls the drivers directly. The [pressure converter](../firmware/rust/pressure.rs)
  controls conversion, sampling and error recovery. Only a ready port
  can transfer. Teardown exits that state first, then
  releases the ADC, dimmer, bus and pins in order. A successful release
  consumes the corresponding token. A failed operation retains the remaining
  work for retry. A reopened ADC starts a fresh conversion.
- The [telemetry queue](../firmware/rust/inbox.rs) counts scale and pressure
  events independently. Each producer reserves a place before the
  nonblocking send. The receiver releases it on consumption, even if it
  preempts the producer. On rejection the sender releases the place and
  records the count and interval of lost observations. Capture drops and
  rejected shot admissions have separate counters. The brew lock adapter
  lends no counter pointers.
- The telemetry consumer owns the 1,024-sample heater ring. Other tasks
  receive a projection. A frame uses the timestamp of its final chunk.
- The [storage task](../firmware/rust/storage/task.rs) consumes its startup
  allocation once. Rust calls the selected operation directly and decides
  when to defer optional work. The [adapter](../firmware/rust/storage/worker_adapter.rs)
  gives a received event or request exclusive use of the shared buffer
  until delivery or execution. Each pass drains up to four capture records and
  four shot events. It checks database readiness after each write.
  The event and detached loss snapshot occupy separate slots in the
  same 2 KiB buffer. A thermal fit keeps its query arena between turns.
  The next close waits in the FIFO until that arena is free.
- [Mounting](../firmware/rust/storage/media.rs) transfers one SD card
  handle from the [driver adapter](../firmware/rust/storage/card_adapter.rs)
  to the storage task. A failed capacity probe saves its error before
  checking card status. Cleanup consumes the handle because IDF can free
  the card before reporting an unregister error. Only a probed volume
  permits database startup or retry. Update journal recovery, log pruning
  to 100 MiB, capture and database startup report failures independently.
  A remount restores the services without repeating cold boot checkpoints.
- The recorder initializes one reusable slot from a
  [typed payload](../firmware/rust/snapshots/event_adapter.rs). Its tag
  and both unions are private. The queue copies the complete event before
  reuse. Storage can read a thermal sample, scale sample, terminal reason
  and preinfusion details or a profile transition only under the matching
  tag.
- The [queue producer](../firmware/rust/recorder/queue.rs) binds a pump
  sample to the active shot and reserves three places for the start,
  terminal and final scale update. A missing reading leaves a sequence
  gap. A lost boundary blocks new records until storage acknowledges
  the affected shots. A second shot can join the same generation and
  change its revision while a write is in flight.
- [Storage health](../firmware/rust/storage/health.rs) reports the media
  and SQLite states independently. A remount clears the current media error
  and retains its count. A change to database readiness wakes the UI after
  releasing the lock. Updates and recording run on the same storage
  task and share its operation name and minimum free stack reading. Zero is a valid minimum. The
  first reading below 2,048 bytes triggers one warning per boot.
- The [storage diagnostics](../firmware/rust/storage/failures.rs) retain
  the first capture and first database failure independently. Each takes
  a queue and volume snapshot before publishing under the data-plane lock.
  A failed capacity probe leaves the failure visible with its SD flag clear.
  Only I/O and open errors can include the VFS message. The health request
  copies both records without probing the card again.
- [Delivery](../firmware/rust/storage/delivery.rs) applies each loss
  outside the lock and clears it only when the generation and revision
  still match. A failed event saves diagnostics before recording the
  loss. An invalidated database retries after five seconds. History
  advances after a successful close or a matching recovery receipt.
  The UI wakes after the lock is released.
- [Capture routing](../firmware/rust/recorder/dispatch.rs) checks the UART
  run cutoff and timestamps before either parser consumes a capture.
  Only original commands qualify the cleaning lamps and flush counter.
  A gap invalidates the interval and pump baseline. The [cycle owner](../firmware/rust/recorder/cycle.rs)
  assembles forwarded replies, reconciles stock idle and holds the clock
  through a gap during native control. A matching [terminal event](../firmware/rust/recorder/cycle/events.rs)
  ends a native shot. A new stock edge requires a release first.
- The [telemetry stream](../firmware/rust/recorder/stream.rs) owns sensor
  readings, sequence numbers and powered intervals. [Thermal inputs](../firmware/rust/recorder/thermal_input.rs)
  update on sensor samples between durable records. The same run cutoff
  applies to forwarded frames and scale admission. During cleaning a
  previous shot can still receive its final scale observations. A loss
  marker follows the tail that is live at delivery.
- The [USB reader](../firmware/rust/usb.rs) tracks ring reads and timeouts.
  The [wire protocol](../firmware/rust/ota/usb/wire.rs) builds READY and ACK
  events, accounts for partial writes and advances after the storage receipt.
  The binding performs the requested operation after each Rust call returns.
  If queuing an abort fails, the next open retries that cancellation.
  A caller cannot take the block from an active writer.
- [Update admission](../firmware/rust/ota/update.rs) reserves the network
  prefix for one backend. The [dispatcher](../firmware/rust/ota/dispatch.rs) allocates
  the job and submits a detached descriptor. [USB](../firmware/rust/ota/usb/sender.rs)
  requests carry no buffer address. The storage worker checks the running
  image before allocating the block. Only a successful receipt grants the
  sender a loan. A timed-out writer retains the block until it settles.
  [Status](../firmware/rust/ota/usb/status.rs)
  takes the record and transfer progress under one lock before formatting.
  The storage worker can run before the queue
  sender resumes. Activation pins the selected image before delivery,
  and a failed send returns it to staged. A sent command cannot overwrite
  the worker's result. Reading an older journal to check a backup keeps
  the activation reservation intact. Status reports only the durable
  offset, including on an interrupted dual-slot HTTP upload. A pending
  health check and an SD upload exclude one another. The update owner
  checks for a matching display acknowledgement on each wake and stops
  waiting once 600 ms have elapsed. An earlier transaction cannot end
  the wait.
- [Staging](../firmware/rust/ota/staging.rs) checks the hash and release
  marker before publishing a candidate. [Readback](../firmware/rust/ota/readback.rs)
  shares one pass for both checks on restore. [Activation](../firmware/rust/ota/activation.rs)
  requires the machine off and 30 seconds of UART silence. It rechecks
  activity during backup and before selecting recovery. Retries reuse a
  backup only after checking the journal identities and the stored bytes.
  Confirmation writes the confirming generation before marking the boot
  valid. A retry can finish from that durable generation.
- A [dual-slot receipt](../firmware/rust/ota/usb/receive.rs) reserves a
  single upload, job and block. The [storage worker](../firmware/rust/ota/usb/worker.rs)
  holds the file, hash and storage lease until close or cancellation.
  The [adapter](../firmware/rust/ota/update_adapter/slot.rs) lends the
  storage scratch for one command. A failed trial promotion cannot mark
  the image valid. If marking fails after durable promotion, the next
  confirmation can retry from the good record.
- The [job directory](../firmware/rust/jobs/receipts.rs) holds eight receipts.
  The [payload adapter](../firmware/rust/job_adapter/payload.rs) allocates
  and copies a completed JSON response outside the lock. The directory
  accepts it only if the receipt is still live. Eviction during allocation
  returns the rejected block for release.
  A reader copies a bounded page under the lock. Replacement or eviction
  returns the displaced block for release outside the lock. The
  [target owner](../firmware/rust/jobs/targets.rs) publishes a new brew
  target and its receipt in the same critical section. The [job adapter](../firmware/rust/job_adapter.rs)
  takes the lock for both kinds of target, receipt reads and payload pages.
  The [concurrent test](../tools/test_target_mirror.py) checks coherent
  publication and disposal of a retired page after unlocking.
- The [SQLite adapter](../firmware/rust/storage/sqlite_adapter.rs) checks
  the calling task before borrowing its private session. The [session](../firmware/rust/storage/database.rs)
  owns readiness and the bounded error message. It copies SQLite's
  diagnostic before cleanup and revokes readiness before draining.
  Only Rust can
  access the [retained statements](../firmware/rust/storage/queries.rs).
  Each [query](../firmware/rust/storage/sqlite_adapter/statements/connection/cache.rs)
  holds a session borrow through binding, stepping, consuming results and
  resetting the cursor. One-shot statements stay borrowed from preparation
  through finalization. A failed bind prevents a partial write. A mutable
  cursor borrow keeps a blob valid until its last use. The next step,
  conversion or reset requires that borrow to end first.
  Rust commits pending readings before opening a durable write, preserves
  the initial error through rollback and invalidates on fatal errors or
  rollback failure. A busy close keeps the connection and heap for retry.
  A failed admission retains its scratch until the caller consumes the
  receipt. The [statement adapter](../firmware/rust/storage/sqlite_adapter/statements.rs)
  holds a session borrow for each driver call. A hook running on the same
  task cannot reenter step, commit or close.
- [Admission](../firmware/rust/storage/request.rs) validates the workspace
  request before handoff. The [queue adapter](../firmware/rust/storage/request_adapter/queue.rs)
  sends a descriptor by value. A recipe's profile allocation can also
  contain the original descriptor. The sender retains only the job ID
  on success, so the worker may free the block before the sender resumes.
  A queue refusal leaves cleanup with the sender. For a staged recipe, the
  [program](../firmware/rust/brew/profile.rs) supplies the initial pump
  setting from the start of a ramp or the value of a hold.
  Rust dispatches all 21 variants and encodes
  [bounded responses](../firmware/rust/storage/json.rs) after database
  calls return. The [worker](../firmware/rust/storage/query.rs) publishes a
  borrowed recipe, stop correction or temperature model before completing
  the job. A [selection](../firmware/rust/pump/state.rs) updates the editable
  recipe and idle pump target under one lock. A failed operation supplies
  a diagnostic and schedules a retry if the connection was invalidated.
  The worker records the job outcome before notifying the UI.
  A [thermal fit](../firmware/rust/storage/fit.rs) keeps its
  accumulator in the session across batches. A conflicting request cannot
  reuse the arena until the fit finishes or is cancelled. The
  [fit adapter](../firmware/rust/storage/fit_adapter.rs) checks the task
  and reserved slot before accessing the next batch. A mismatched arena
  cannot consume the active fit. The [query worker](../firmware/rust/storage/request_adapter/worker.rs)
  holds a single loan of the command slot and response buffer through
  completion. [Shot admission](../firmware/rust/storage/admission.rs)
  takes either an event or a loss snapshot by reference.
- The [learning owner](../firmware/rust/storage/corrections.rs) counts
  outstanding stop writes and temperature resets, and publishes both
  snapshots under the data-plane lock. Only the matching job can resolve
  the latest reset. A reset observed after calculation cancels
  the write. A reset during commit can leave a newer record in SQLite.
  The publication check prevents the older fit from overwriting the live
  model and the reset error. Reopening the database cannot resolve the
  pending reset or clear its error.
- The [capture writer](../firmware/rust/storage/logs.rs) lives in its own
  96-byte slot in the storage allocation. The task borrows the 2 KiB
  workspace for either the record and identifiers or a directory scan.
  A separate JSON buffer holds the encoded line. The writer resumes
  the newest file if it is below 8 MiB. It prunes the oldest captures
  independently of the resource history limit. A range request must
  name a published entry.
  Reading the active file flushes and syncs it before refreshing the
  catalog. The caller receives a job receipt with at most 4 KiB of data.
  Activation borrows the same writer to close and reopen the log.
- [Resource history](../firmware/rust/storage/resources.rs) reserves two
  2,048-byte rows in PSRAM. Startup releases a partial allocation and
  returns both rows if the storage task fails to start. Submission can
  borrow a row only after startup publishes the pool. The producer
  copies the sample outside the lock and returns without waiting for SD.
  The storage task terminates a partial final line before appending,
  rotates before a row would exceed 4 MiB in the current file or
  8 MiB across both files, then
  flushes, syncs and closes the file. The row stays reserved through
  catalog refresh. A failed write counts as a drop and releases the row.
- [Database startup](../firmware/rust/storage/restore.rs) opens the store
  and restores the selected revision and validated program together. It
  publishes each learning record before reusing the same PSRAM slot. An
  optional read can fail while the connection remains usable. A fatal read
  revokes the connection, marks storage degraded and schedules a retry
  after five seconds. A missing selection closes the database without
  publishing a partial recipe. Retry skips the one-time boot checkpoints.
- [Recipe edits](../firmware/rust/storage/recipes/edits.rs) commit profile
  chunks, an immutable revision and its index in one transaction. A lookup
  joins the original revision for each [recorded shot](../firmware/rust/storage/history.rs).
  [Statistics](../firmware/rust/storage/history/statistics.rs) use a rowid
  snapshot and a timestamp and ID cursor. [Learning](../firmware/rust/storage/learning.rs)
  rejects duplicate training and publishes only committed updates.
- The [pump recorder](../firmware/rust/pump/state/capture.rs) keeps two
  PSRAM slots across client changes. Rust restores the flow debug setting
  once per boot, independently of raw UART capture. A failed allocation
  leaves NVS untouched. A failed save restores the prior live setting and
  reports the driver error. A pending command delays sealing
  until its receipt or cancellation. The [storage task](../firmware/rust/storage/debug.rs)
  takes the entire sealed slot out of the directory, writes ordered V1
  records outside the lock and returns the slot for retry on SQLite busy.
- The [upload task](../firmware/rust/ota/stream.rs) receives into two
  64 KiB PSRAM blocks. A queue transfers a block and its length together.
  Only the task that opened the transfer can return a block or finish.
  Setup failure releases every acquired handle. Cancellation returns the
  last lease and waits for the receiver before freeing either buffer.
- The [VFS owner](../firmware/rust/storage/vfs.rs) reserves one main
  database path and admits its matching rollback journal. A competing
  open or foreign journal fails before it can create a file. Closing
  the main file releases the reservation. During a shot commit Rust
  preserves the first file error through rollback, statement cleanup
  and close. Outside a commit scope the most recent error is visible.
- [On open](../firmware/rust/storage/schema/startup.rs), Rust checks the application ID and schema version before writing.
  An existing unversioned file must pass integrity and contain no user objects.
  [Migrations](../firmware/rust/storage/schema/migrations.rs) commit one version
  at a time. The optional pressure columns preserve compatibility with the
  previous image. [Schema detection](../firmware/rust/storage/schema.rs)
  resolves the column on the main table with a zero-row query. Preparation,
  stepping and finalization remain in the SQLite stack analysis.
  Recovery removes orphan thermal samples and marks interrupted
  shots before the event consumer starts.
- The [rotation owner](../firmware/rust/display/rotation.rs) keeps the
  requested orientation separate from the geometry applied to the panel.
  The display takes a token under the data-plane lock and performs the
  canvas operation after releasing it. Only the matching completion can
  publish geometry. An older success may change the physical orientation
  while a newer request remains pending. An older failure leaves that
  request intact. Touch acknowledges the pause on its next poll, even
  when it starts after the request.
  The [display task](../firmware/rust/display/worker/orientation.rs)
  retries when the UI mutex is busy. It validates the panel dimensions
  before allocating the sprite. A failed allocation or size mismatch
  triggers an attempt to restore the previous canvas. Only a successful
  replacement invalidates the capture and presents the blank frame.
- The [display worker](../firmware/rust/display/worker.rs) selects the
  startup diagnostic and stops the task after a rotation error or a failed
  allocation of task state or sprite. Only a sprite failure increments the display error
  count. When touch is unavailable the worker requests a button sample.
  [Frame comparison](../firmware/rust/display/projection.rs) checks
  the graph sequence and the fields of the current view. It compares
  floating-point bits so unchanged missing readings can skip a redraw.
- The [display worker](../firmware/rust/display/worker.rs) requests sleep
  once on entry to idle. It finishes composing the first frame before it
  wakes the panel. A busy layout mailbox leaves the screen asleep.
  [Touch and display](../firmware/rust/display/handoff.rs) share an atomic
  panel state and a coalescing wake flag. The workspace cannot supply its
  own readiness flag.
- [Presentation metrics](../firmware/rust/display/presentation.rs) record
  the cycle and presentation intervals, preparation and transfer times,
  and missed deadlines under the existing lock. A cycle taking at least
  200 ms resets the next wait before the capture is published.
  Rust projects frame and skip counts, layout availability, errors
  and geometry into detached status on read. A successful rotation
  clears UI availability and discards retained touches under the same
  lock. The touch cursor and overwrite count survive the transition.
- The [UI mailbox](../firmware/rust/display/mailbox.rs) holds the parser
  scratch space and a separate retained layout in one PSRAM allocation.
  Startup attempts the allocation once. A failure leaves editing unavailable
  and lets the other workers start. Only one parser can borrow the command
  and graph buffers, including while the binding has released the VM lock.
  Submission checks the current geometry under the UI mutex. Identical
  frames refresh the timestamp without advancing the content generation.
  A nonblocking snapshot copies changed content into the display task's
  detached buffer. Rotation invalidates the retained frame before unlocking.
- The [recipe owner](../firmware/rust/brew/recipes.rs) copies the display
  recipe and progress under the data-plane lock. It copies one stage and
  its time mask when the executing shot or stage changes. Editing the
  selection cannot retarget the running shot. The [observation](../firmware/rust/display/observe.rs)
  distinguishes a pending request, a live shot and an independent stock
  timer. It breaks the graph across stale readings and sensor resets.
  [Goals](../firmware/rust/display/goal.rs) use completed intervals on
  the shot clock. A pressure threshold and a safety timeout never supply a
  planned end time. The [display owner](../firmware/rust/display/projection.rs)
  applies navigation to a detached frame. A plan or history page cannot
  replace the live model published to the controller.
- A [screenshot](../firmware/rust/display/capture.rs) keeps the geometry
  and request ID from admission. The display task takes the pixel buffer
  out of the slot while holding the capture mutex, then releases the mutex
  before allocating or copying 230,400 RGB bytes. Status stays available
  during the copy. Release reports busy and reads report that the frame
  is pending. A rotation invalidates a pending request and preserves an
  already completed frame. Release clears the metadata and keeps the
  allocation for reuse. The workspace can read at most 4,096 bytes at once.
- The [display owner](../firmware/rust/display/timing.rs) tracks wake
  deadlines, layout generation and staleness. Rotation invalidates the
  layout. An acknowledged overlay stays active until a layout replaces
  it. A failed mailbox read cannot wake a blank panel.
  The panel and mixer execute on separate stacks.
  The [composition loop](../firmware/rust/display/compose_adapter.rs)
  borrows the admitted commands and selects the retained page. The first
  chart decodes samples in the task's scratch buffers. Subsequent charts
  reuse them and choose their own shot windows. The [renderer](../firmware/rust/display/canvas.rs)
  receives typed slices. Only the synchronous [preview adapter](../firmware/rust/display/canvas_adapter.rs)
  borrows foreign sample arrays. The [worker](../firmware/rust/display/worker.rs)
  reads a detached sound snapshot and retains speaker readiness. It
  sequences cue playback, volume changes and recovery from a failed
  speaker start. The M5 adapter reports the result of each device call.
  The [display settings](../firmware/rust/display/settings.rs) publish
  volume and mute together in one atomic word. Another word holds both
  ends of the sleep schedule and its flags. Rust rejects an invalid
  change before replacing either setting. The panel loads a schedule
  only when idle and uses the same snapshot to decide whether to read
  the clock and whether to sleep.

The [Rust display worker](../firmware/rust/display/worker.rs) enables
screenshot requests after canvas setup, publishes power after the driver
returns and records skipped frames, wake, sleep and presentation timing.
Startup resets screenshot availability before admitting work.

The [BLE diagnostics owner](../firmware/rust/scale/diagnostics.rs) keeps
boot-lifetime receive counters and 16 link events under the radio lock.
Only a successful termination request can claim a later failure or
disconnect with the same handle and generation. Polls copy 24 bytes of
link metadata. An explicit history request copies the 792-byte snapshot
and sorts it after releasing the lock.

The [Rust manager](../firmware/rust/scale/manager/link.rs) consumes the
same callback records that NimBLE queues. It checks the connection handle,
generation and peer MTU evidence against the live link under one lock.
It parses advertisements outside the lock and admits candidates only for
the current scan. A pending timer write leaves a tare at the queue head
until the receipt arrives. A matching disconnect cancels the timer and
probe and updates optional diagnostic history before a manual scan can
resume. A host reset records the old peer and pending tare outcome before
invalidating the link. A late reset cannot overwrite an earlier failure.

Only the manager drains the notification ring. It borrows the
[GATT state](../firmware/rust/scale/gatt.rs) exclusively for each
transition. The [sample processor](../firmware/rust/scale/samples.rs)
consumes each notification and closes the batch before delivering
losses. Its sample batch and loss counters stay private. It releases the pipeline lock before taking the
lifecycle lock, copies the peer and callback loss interval together and
releases that lock before recording. A critical callback overrun fails
the manager and retains the loss interval for the recorder.

The [manager replay](../tools/native_transport/test_scale_manager.c)
checks loss reporting, sample validity and event order. It also arms a
real ATT trace and checks that the manager returns to an idle wait after
expiry. The diagnostic build includes this deadline alongside timer, tare
and retry deadlines. The [link replay](../tools/native_transport/test_scale_link.c)
checks stale and matching replies, invalid callbacks and the sanitized
name, service and signal strength in the public candidate list.

The [display worker](../firmware/rust/display/worker.rs) reads the initial
rotation, releases the lock for panel setup and checks the dimensions
before allocating the sprite. The [projection adapter](../firmware/rust/display/projection_adapter.rs)
collects detached machine, brew input, brew status, pump, pressure and
scale readings. It copies the selected recipe and UI context under the
data-plane lock and drops the recipe borrow before sampling Wi-Fi.
[Frame refresh](../firmware/rust/display/observe.rs)
samples the wall clock on a new shot, projects the frame and publishes
it before waking the UI. The [display task](../firmware/rust/display/worker/buffers.rs)
owns the projection, layout, drawing scratch space, upload status and
retained frame in one PSRAM allocation. The driver constructs the
canvas, surface and network record at the start, then returns three
disjoint regions. The Rust worker takes the aligned tail once, keeping
the private buffer layout out of the platform interface. The panel
exchange carries the current operation and its arguments. The Rust task
retains the speaker, power and rotation state, initializes the model,
compares frames, acquires the layout, composes drawing commands and
services capture after transfer.
The VM copies the stage inputs before submitting the display context.
Rust normalizes the chart times before publishing them.

The [rotation worker](../firmware/rust/display/worker/orientation.rs)
checks whether the UI is busy before changing the panel. It releases
the UI mutex over hardware operations and sprite allocation. At commit
it checks for a newly installed mailbox and invalidates the previous
layout while holding the current mutex. The [rotation replay](../tools/test_display_capture.py)
publishes an old frame during sprite allocation. That frame cannot
survive a successful rotation. A failed rotation restores the canvas. Completion
captures the touch task under the data-plane lock and signals it after
unlocking. A newer pending request keeps touch paused.

The [scale manager](../firmware/rust/scale/manager.rs) copies the scan
generation, address, signal strength and up to 31 bytes of advertising
data before the NimBLE callback returns. The [machine replay](../tools/native_transport/scale_machine.c)
overwrites the advertising bytes before the manager consumes the event.

The [radio ingress adapter](../firmware/rust/scale/handoff_adapter.rs)
checks the notification connection, generation and attribute before
copying up to 20 bytes from NimBLE. It retains the original length for
malformed-frame reporting. Failed copies and full rings have separate
counters. Other callbacks retain their timestamp or sample one when
absent. A lost callback still wakes the manager to consume the loss.
[Discovery admission](../firmware/rust/scale/client.rs)
reserves a scan or candidate and commits the zero-wait send result
under one owner lock. Only an accepted selection changes the remembered
device. Publishing the selection and waking the manager happen after unlock.

The [touch worker](../firmware/rust/display/touch.rs) owns polling, pause
and wake decisions, gesture history and event delivery. The
[rotation adapter](../firmware/rust/display/rotation_adapter.rs) owns task
registration and the initial request. The task selects a 20 ms period
and reports startup progress. The driver updates M5 and returns a raw
sample. Rust timestamps the event, rechecks geometry and commits the
event to the history owned by the same rotation state. Reading a touch
batch returns a detached copy with its cursor and geometry.

The [radio startup owner](../firmware/rust/scale/start.rs) reserves both
queues, checks controller memory and arms the start deadline. A failed
allocation releases uncommitted buffers. [Startup replay](../tools/native_transport/test_scale_start.c)
covers failure and retry. The [queue adapter](../firmware/rust/scale/start_adapter/queues.rs)
publishes the request and callback queues only when the manager has a
permanent task handle. The machine replay delivers a host synchronization
event before task creation returns as well as after it returns.
The [status adapter](../firmware/rust/scale/report_adapter.rs)
takes a consistent copy of the radio state. The timer, brew stop input,
display and telemetry consume the same readiness and freshness rules.
The [callback owner](../firmware/rust/scale/manager.rs) builds link events
from GAP fields, including peer and local parameters when present.
The [link adapter](../firmware/rust/scale/diagnostics_adapter.rs) checks
the generation on both sides of the NimBLE descriptor lookup. A cancelled
attempt during that lookup leaves no stale connection details in history.
The Rust manager records the reason and result of each termination attempt.
It owns scan settings, connection timeout, the setup deadline, [GATT
requests](../firmware/rust/scale/gatt.rs) and their arguments. The
[NimBLE replay](../tools/native_transport/scale_gatt_replay.h) checks the
driver calls with the production adapter in both build variants.
The manager submits sensor events through a reusable inbox message.

A single [radio record](../firmware/rust/scale/lifecycle_adapter.rs)
holds the live link, [timer](../firmware/rust/scale/timer.rs), bounded
event queue, tare result and startup memory readings. A diagnostic
build adds receive counters, connection history and trace metadata to
that record. Rust acquires the radio lock for the callbacks and each
detached query. Sorting and Python allocation happen after release.
The [trace test](../tools/native_transport/test_connection_trace.c)
requests a page during the mbuf copy. It sees no packet until that
slot is complete. A missing status cannot acknowledge a read.

The [host callbacks](../firmware/rust/scale/handoff_adapter.rs) report
sync, reset and terminal exit to Rust. The replay exercises both
failure paths. A late sync cannot re-enable the detached scale.

## VM handoffs

The audit covered Coffee's bindings against the pinned MicroPython
v1.27.0, including the read and write buffer slots, string and list
access, calls that can run Python, GIL exits and teardown. No machine
owner needs to retain an address in the Python heap. For a new binding,
first identify the last call that can convert an object, run an event
hook or release the GIL. Borrow a buffer after that point, or copy it
before that call. Finish Rust borrows before constructing a result or
raising a Python exception.

| Input | Lifetime at the boundary |
| --- | --- |
| [Protocol](../firmware/rust/control/codec_adapter.rs) | Validation and decoding borrow the input through a single call. Repair uses a local copy. Making a frame and decoding signals finish writing native outputs before Python allocates a result. The [codec](../firmware/rust/control/codec.rs) uses the same descriptors, checksum and signal decoder as the forwarding path. |
| [Generated UART commands](../firmware/rust/transport/submit.rs) and [control injection](../firmware/rust/control/request_adapter.rs) | The [UART owner](../firmware/rust/transport/forward.rs) checks the full direction and the 1–64 byte length before narrowing the port or borrowing the payload. The producer copies bytes into a fixed transfer before queue admission. Injection copies the frame into the control owner's request. Neither completion uses the caller's payload. |
| [Brew](../firmware/native_transport/coffee_uart_brew_api.inc.h) and [machine event filters](../firmware/native_transport/coffee_uart_data_api.inc.h) | The binding copies the fixed-size configuration or baseline before issuing a request. Each event read uses its own batch. The [Rust filter](../firmware/rust/transport/capture/subscription.rs) returns the selected batch index, time and field changes with the updated baseline. No event pointer crosses into the VM. |
| [Display](../firmware/native_transport/coffee_uart_layout.inc.h) | The binding copies trace bytes and typed arguments. [Rust admission](../firmware/rust/display/admit.rs) checks the full command name, arity, drawing limits, text size, graph masks and timing. It accepts the legacy format without a pressure trace. Chart previews read exact lists or tuples of built-in numbers and box copied batches only after painting returns. |
| [Update streams](../firmware/rust/ota/stream_adapter.rs) | The normal and restore paths convert numeric arguments before acquiring the prefix. Rust copies up to 512 bytes into owned storage. Only the socket descriptor and native data survive admission. Both update writers borrow each body block from a task-local reader. The reader releases the block before advancing and joins the receiver on early return. |
| [Recipe program](../firmware/native_transport/coffee_uart_recipe_api.inc.h) | Obtain the buffer before borrowing the immutable document string. Rust copies both during the call. |
| [Text fields](../firmware/rust/client.rs) | C checks VM types. Rust validates and copies identities, capture IDs, shot labels and notes. Statistics timestamps are converted to signed 64-bit values with range and digit errors reported separately. |
| [BLE selection](../firmware/native_transport/coffee_ble_configure.inc.h) | The address type conversion can invoke Python. It finishes before the binding borrows the address text. The manager gets a decoded address. |

The [pinned Unix VM test](../tools/test_embedded_release.py) runs the
firmware bindings with garbage collection during BLE argument conversion,
sliced buffers, invalid text, repeated UI publication and rejection. It
distinguishes literal and dynamically created strings from byte strings,
checks multibyte text limits and rejects malformed drawing commands.
The [host fixture](../tools/native_transport/embedded_bindings.c) checks
the native call counter at the display and UART transmit mutexes.
The VM accepts a four-argument control open or a fifth Boolean role
and reaches Rust's attachment check. Wrong argument counts, integer
roles and `None` raise `TypeError`. After admission the test publishes
a control plan, retries it with the original and a
conflicting generation, and submits a service claim. It overwrites and
drops a sliced injection buffer, collects the Python heap and checks the
actual frame retrieved from the control owner.

Control polling and log listing use the [same scratch allocator](../firmware/native_transport/coffee_uart_target_logs.inc.h).
The fixture checks fallback to internal RAM, failure of both native
allocations and failure while building a Python result. It locks the
interpreter heap for the last case. Each binding must release its
native buffer and succeed on retry. The control binding also releases
its buffer before raising a stale session error. The Unix tests cannot
exercise CoreS3 restart scheduling or establish device timing and
memory margins.

The [control binding](../firmware/native_transport/coffee_uart_control_binding.inc.h)
calls [Rust preparation](../firmware/rust/control/request_adapter.rs)
with the GIL held. The [decoder](../firmware/rust/control/buffer_adapter.rs)
returns the same bounded input span for hashing. Rust initializes the
digest slot before calling the driver. Only success admits the detached
command and digest to a waiting owner. The binding releases its native
scratch on every exit. Close uses a copied session ID and an integer
request ID. All three calls return a detached receipt. The [claim replay](../tools/native_transport/control_claim_replay.h)
races admission on both UART directions, including a failure after
taking the first transmit lock.

[Brew commands](../firmware/native_transport/coffee_uart_brew_api.inc.h)
use a per-call native reply. The GIL protects the list of outstanding
replies. Normal completion, a boxing exception and VM teardown each
retire the corresponding storage. The [restart test](../tools/native_transport/test_vm_reply.c)
interrupts the caller after native completion and before GIL reacquisition.
The [brew mailbox](../firmware/rust/brew/runtime/mail_adapter.rs)
detaches status and the last revocation under one lock. A command
issued before a mid-frame reset retains the original pair. A query
keeps its own VM allocation under the GIL so a reentrant read during
boxing cannot change the outer result. The display and telemetry task
read status directly into their own slots.

Brew revocation carries no VM buffer. Layout submission passes only the
command count, graph flag and geometry generation across the GIL exit.
The [Rust parser guard](../firmware/rust/display/mailbox_adapter.rs)
consumes the reservation on validation or submission and releases it
on every return. The binding returns an incomplete parse directly.
Admission runs before waiting for the UI mutex. Publication checks the
geometry again under the mutex, so rotation during the wait cannot
install an obsolete frame. A short final trace rejects the frame and
the next valid parse can reuse the slot.

[USB input](../firmware/native_transport/coffee_usb.c) borrows a writable
VM buffer for one drain. Polling and event handling can run Python.
The binding reacquires the destination after either callback and
rejects a size change before removing another byte from the ring.
The [binding test](../tools/native_transport/test_coffee_usb_bulk_read.c)
moves the destination during argument conversion, polling and a yield.

The [recipe submitter](../firmware/rust/storage/request.rs) chooses
create or revise, checks the document envelope, copies the program
and text into owned memory and validates the aligned stage program.
The storage task receives ownership on successful enqueue. Rejection
releases both allocations. Editing remains independent of shot state.

The [brew mailbox](../firmware/rust/brew/runtime/mail.rs) validates
PID settings for brew, preheat and steam before taking the command
lock. The [flow owner](../firmware/rust/pump/state/commands.rs)
checks calibration or learning data and returns the disposition
of that write, including a stale revision. The VM never infers the
result from a later read. The [flow binding test](../tools/native_transport/test_flow_binding.c)
clears a list during numeric conversion. The original items still
reach the owner because the binding copied the handles first.

[Soft reset](../firmware/native_transport/coffee_uart_system_api.inc.h)
calls the [Rust detach owner](../firmware/rust/vm_adapter.rs) with the
GIL held. Each of the six tracked call sites completes its native work
before reacquiring the GIL. Once the count is zero the owner retires
abandoned replies, then detaches the client. If a call is still in flight
after eight seconds the owner retains the replies and the board resets. The separate owner wait uses only
a timeout and a machine-lifetime wake primitive. It holds no client
authority, VM memory or parser reservation across the wait.

[UART authorization and completion](../firmware/rust/control/authority.rs)
borrow the control state and frame directly. The [water mode](../firmware/rust/control/owners.rs)
and [pump priming](../firmware/rust/brew/input.rs) checks also use private
Rust calls. Panel composition, BLE timer and notification handling,
startup, OTA and storage also call their Rust owners directly. The
[recovery entry](../firmware/rust/ota/recovery_adapter.rs) owns
board setup, SD processing and slot selection through private Rust
operations. The
[linked checks](rust-stack.md#how-to-check-the-argument) track the
private functions by their qualified paths. The comparison harness
can still reach the production owners through host-only bindings.

The [machine event owner](../firmware/rust/transport/capture/events_adapter.rs)
reserves its ring at startup. The telemetry writer publishes a decoded
frame or gap under the same lock as the detached batch reader and
signals the consumer after unlocking. Pump link and pressure readings
also stay in [Rust storage](../firmware/rust/pump/readings_adapter.rs).
The startup error slot remains unavailable to readers while startup
records a failure.

## Remaining native boundaries

In the two [verified builds](rust-stack.md#verified-image-identities),
the Coffee C and C++ objects in the main image have six spinlocks,
control blocks for five queues and two semaphores, two logging markers,
the SQLite VFS table and the 1,024-byte RTC region. These are the
writable symbols outside the SQLite amalgamation and platform libraries.
In recovery the only writable symbol in the Coffee objects is the RTC
region. This inventory covers static storage. Ownership of allocated
buffers and handles is described above.

For each main and recovery image, the audit compared the global
`coffee_*` text symbols in `libcoffee.a` and the linked ELF against the
link map's cross-reference table. Each exported Rust function present
in both had a C or C++ reference. The recovery image has one such
entry, `coffee_recovery_run`. The [private entry checks](rust-stack.md#how-to-check-the-argument)
continue to cover the internal Rust calls after removal of their C
interfaces.

The [telemetry worker](../firmware/rust/recorder/worker.rs) owns its
PSRAM workspace, waits for one message, checks authority, processes
the message and settles deferred stops and loss reports. [Publication](../firmware/rust/recorder/telemetry.rs)
uses the run admission time and the most recent loss cutoff. Using the
worker's wake time instead discarded the first valid queued reading.

The [stop reader](../firmware/rust/brew/stop.rs) revokes a detached
client's readings and rejects stale publications. A replacement client
on the same UART run must acquire fresh inputs. A passive machine shot
keeps its clock, recorded ID and recipe through that change. A transport
stop or an owner-managed shot follows the teardown path.

The [brew reader](../firmware/rust/brew/observation_adapter.rs) and
[display projection](../firmware/rust/display/projection_adapter.rs)
take scoped views of the machine. Only detached data reaches the caller.
The [clock owner](../firmware/rust/clock.rs) handles network changes,
time synchronization and recovery from startup errors. The driver runs
the selected SDK operation and returns its result before Rust
chooses the next step. The interval update runs on the TCP/IP thread.
Only the static server address can outlive that call.

[Display admission](../firmware/rust/display/admit.rs) uses the complete
byte length of a field name. An embedded NUL cannot turn an unknown
field into a known one. The [parity comparison](../tools/native_transport/compare_display.c)
checks every generated field ID against the original model. Font names
and text limits use the same Rust admission rules on the host and target.

The [release index](../firmware/rust/release.rs) compares the full path,
including any embedded NUL, and checks the asset extent against the immutable
firmware payload. No VM string is retained. The VM stream holds just a
flash slice, position and closed flag. Rust validates exact reads, short
stream reads and seek positions before the binding updates the cursor.
The [Unix MicroPython test](../tools/test_embedded_release.py) reads every
asset, checks failure leaves the position intact and rejects a path whose
valid prefix used to alias an asset after truncation.

The [CPU sampler](../firmware/rust/cpu.rs) owns the role assignments and
a single reusable collection buffer. A nested request cannot overwrite
the rows during boxing. Release and VM teardown both end the loan.
The [brew launcher](../firmware/rust/brew/runtime/mail.rs) allocates its
event batch in PSRAM and reserves the mutex before starting the task.
Failed creation releases the mutex and the batch. A successful launch
gives one worker the batch for its lifetime. Each event read borrows
that batch through processing. The [runtime](../firmware/rust/brew/runtime.rs)
cannot keep a pointer into the event batch between turns. The [mailbox](../firmware/rust/brew/runtime/mail_adapter/management.rs)
publishes the worker and producer mutex together. A submission cannot
enter a half-started mailbox. The task stack query copies its permanent
handle before calling FreeRTOS. The [supervisor replay](../tools/native_transport/uart_scheduler.h)
faults and restarts an actual port pair.

The [SD journal](../firmware/rust/ota/record.rs) and
[USB update authority](../firmware/rust/ota/usb.rs) validate typed
records. The [SD adapter](../firmware/rust/ota/record_adapter.rs)
ties borrowed release and transaction identifiers to the caller.
The [USB adapter](../firmware/rust/ota/usb/record_adapter.rs) lends
a byte view of the initialized record for its checksum.

The [startup journal](../firmware/rust/startup.rs) owns the boot sequence,
trial identity, resource samples, [schema 2 encoding](../firmware/rust/startup/json.rs)
and previous failure record. A private writer lease serializes the
compile hooks with storage and main checkpoints. The VM filename is
borrowed only while comparing it with the installed release. If a
compile hook cannot obtain the lease, it leaves the payload path intact.
Only the [NVS adapter](../firmware/rust/startup_adapter/nvs.rs) handles
raw blobs and it closes the journal on every exit.

Telemetry and touch each publish two milestones. Display publishes up
to three, including early exits. The [worker slots](../firmware/rust/startup_adapter.rs)
hold only a stack sample and static strings. Each slot is claimed once
and published with release ordering. Flushing stops at the first
unpublished slot. Workers never wait for the journal or write flash.

The [retained record owner](../firmware/rust/retained.rs) associates a
trial with the matching release and transaction, preserves it when that
release starts, and clears it on a different release. The [watchdog](../firmware/rust/retained/timeout.rs)
prefers a free slot, protects a genuine panic for the same candidate
and treats a matching timeout as already recorded. Rust clears the
snapshot and fills in the timeout payload in place, including the
candidate generation, deadline and elapsed time. The [RTC adapter](../firmware/native_transport/coffee_panic_record.c)
rechecks the generation, commit and checksum before writing. It shares
the header and commit protocol with cache-disabled fault capture.
The [linked tests](../tools/test_firmware_stacks.py) check that every
instruction reachable from the four fault hooks resides in IRAM.

The adapters must enforce initialization, alignment, lock scope and
non-reentry. Rust lifetimes cannot enforce the end of a raw pointer loan
after it crosses the ABI. A bounded command count alone gives no latency
guarantee.

## Verification

The [scale tests](../tools/test_bookoo_scale.c) exercise startup errors,
timeout and retry through the Rust lifecycle. The [callback replay](../tools/native_transport/test_connection_trace.c)
checks stale and current connection generations. The [manager test](../tools/native_transport/test_scale_manager.c)
runs startup and queue service through the production task.
The [discovery replay](../tools/native_transport/test_scale_discovery.c)
covers a full queue, a stale completion during a new scan, a peer with
the same bytes and a different address type, and disconnects before and
after the manager takes a request.

The [port replay](../tools/native_transport/test_uart_ports.cpp) runs the
Rust supervisor with the production queue adapter. It races interrupts
with attachment and removal, rejects incomplete installation and delays
a command submission past worker shutdown. A failed driver deletion
must preserve the cancelled receipt and the discard total across retry.

The [layout replay](../tools/native_transport/test_display_layout.cpp)
checks failed allocation, parser contention, a full 320-command frame,
identical submissions, graph replacement and stale geometry. The
[display-loop replay](../tools/test_display_capture.py) submits frames
through the same Rust parser reservation and publication entries. It
injects mutex contention during wake and after the update overlay.
The same replay checks plan edits against the published model, changes
the recipe during extraction and checks pressure ramps, counted stages,
stock brewing, sensor gaps and flushing.

The [screenshot replay](../tools/native_transport/test_display_capture_geometry.cpp)
calls the same request, status, read and release entries as the workspace.
It checks stale runtime IDs, allocation failure, rotation during a pending
request, portrait pixels retained after rotation and access during copying.
Rust returns the touch notification decision with the rotation result.
When the capture mutex stays busy for the 20-millisecond rotation wait,
the next copy rejects the old generation before borrowing panel pixels.
Rust signals a UI wake after the replacement canvas reaches the display.
The display loop reads the frozen screenshot in pages after sleep, wake
and replacement of the update overlay.

The [rotation tests](../tools/native_transport/test_display_rotation_state.cpp)
queue a change during panel startup and reject duplicate and stale
completions. The [display loop](../tools/test_display_capture.py) injects
a busy UI lock, unexpected dimensions, canvas failure and a concurrent
request while the driver runs. During transfer of an update overlay,
the replay changes the active transaction. The production update owner
receives the acknowledgement after transfer and applies it only to the
transaction shown on the panel. The [worker](../firmware/rust/display/worker.rs)
reads update status through the same Rust owner used for workspace queries.
The replay also replaces a pending dual-slot record with a corrupt lookup
and checks that the panel restores the UI without reusing stale status.

The [lease replay](../tools/native_transport/test_uart_leases.cpp) starts
the production Rust supervisor inside the task creation call. It rejects
a missing profile, partial allocation and either occupied port. A failed
launch releases both ports. Nine subsequent sessions share a single
reservation through allocation and grant failures. The test delays a worker
past the join timeout, then checks that no queue was deleted before its
completion signal. Both workers resume without another task allocation.

The [UART tests](../tools/test_native_transport.py) run both Rust workers
with host queues. They exercise a claim between admission and execution,
an observed reply during priming, a successful pump-off frame before a
queued command, full-duplex traffic and a shutdown racing a producer.
A second owner can publish as soon as the control mutex is released. The
older caller must leave that owner's routes intact. The tests also try
to reenter a live direction and cancel startup with cleanup pending.
The [frame tests](../tools/native_transport/test_steam_water_forwarding.cpp)
split input across reads, revoke a steam edit, and check the emitted
bytes and receipt for a stalled injection. They also check an expired
injection, a zero-byte timeout and a complete write. The submission
tests exercise a completion before the producer returns and a change
of authority while waiting for the transmit lock. Tests also read back
the FIFO counts, the minimum stack margin across both workers and the
first fault after a reset. A delayed handoff from run 17 used to erase
the ready snapshot for run 18. The publisher test checks that the
snapshot and epoch survive both the stale handoff and its cancellation.
It also covers generation wrap and reattachment on the same run. The [latency tests](../tools/test_runtime_profile.py)
exercise the production histogram at its bucket and saturation limits.

The [combined replay](../tools/native_transport/machine_replay.hpp) links the
Rust owners, native adapters and SQLite without MicroPython. On macOS,
the focused replay passed with both MicroPython source paths unset.
The executable's symbol table contained the UART, brew, pump, display,
touch, scale, telemetry and storage task entries. Inspection with
`nm` and `otool -L` found no MicroPython symbols or library. A separate
[boot test](../tools/test_panic_record.py) runs the watchdog on a pending
image and checks the timeout record before restart.

The [host runner](../tools/test_shot_storage_pipeline.py) schedules the same brew,
telemetry and storage tasks across two workspace lifetimes. It lets
telemetry observe detachment separately or after reattachment. Both
schedules check public snapshots, collected job results and durable data.
The capture file must show both clients in order on the same profile.
The [startup replay](../tools/native_transport/startup_replay.hpp) observes
committed blobs. It checks both failed launches and one successful
startup, then checks all seven worker messages in order. The speaker
failure remains visible when the client confirms health during the
shot. Subsequent attachment and storage faults leave that record intact.
The [radio harness](../tools/native_transport/scale_machine.c) substitutes
NimBLE operations and feeds packets through the subscription. The Rust
manager handles discovery, connection, descriptor writes, verification
of the automatic tare and notifications at 8 Hz. A stale generation cannot
enter the sample stream. The recorder waits for stable weight after the
machine stops and persists 36.00 g.
The [panel replay](../tools/native_transport/panel_replay.hpp) rotates the
display during a press, checks the pause acknowledgement, rejects a
stale layout and checks the touch cursor after three overwritten events.
It also freezes a portrait screenshot during the shot, switches clients
during forwarding, rejects stale release and denies release during an RGB
copy. The new client verifies the final pixel before freeing the slot.
The [UART replay](../tools/native_transport/uart_replay.h)
starts the same two [Rust workers](../firmware/rust/transport/worker_adapter.rs)
as the device. Its [scheduler](../tools/native_transport/uart_scheduler.h)
parks the threads at driver calls. Rust chooses between commands and RX,
forwards frames and settles receipts. One generated write arrives while
the queue sender is still inside the platform call. The replay replaces
the client before returning to that sender, checks the replacement's
command and verifies the bytes and capture cutoff for both writes.
The event cursor resumes at sequence seven after six Gicar frames. The seventh event is an unchanged LCC frame
split across the handoff. Five more Gicar frames restore fresh stop
input before a final physical button edge ends the original shot.

The replay fails storage creation twice and checks cleanup with a partial and a
complete history pool. The third attempt succeeds. The replay
uses the [client harness](../tools/native_transport/test_machine_session.c)
to attach a workspace before the shot and replace it between bytes two
and three of a stock frame. The old wake request expires on detach.
The same harness tries a stale client, a mismatched profile, an invalid
lease and a competing open. It checks that the original session still owns
the request ledger. A reset timeout prevents a replacement from attaching.
Retrying without a brew worker releases the pump and clears the ledger.
A fault while publishing stop input withdraws that run. The next retry
restores command admission. A later fault closes the active session and
reports the worker code to brew before waking the supervisor.
The stored shot retains the first runtime, profile and firmware IDs.
The storage worker selects a recipe at 75% and applies an edit to 65%
during the shot. The shot keeps revision 1 at 75%. The [dimmer driver](../tools/native_transport/pump_replay.hpp)
delays the 75% acknowledgement by 40 ms and submits a 56% override.
The worker records the 75% receipt and sends 56% with the new generation.
The completed shot has a single start and stop spanning the client change.
A subsequent revision fails at VFS sync. A queued learning reset is
still pending one microsecond before the five-second retry deadline.
At the deadline the storage task reopens SQLite and completes that
request. The live selection is revision 2 at 65%. The shot still
references revision 1. The worker closes its connection before the
test opens a fresh one to inspect the saved records.
Separate database failures exercise a missing directory, an absent
selection and a learning row with an oversized profile key. The replay
also forces queue refusal during a SQLite statement and during commit,
checks the live and durable revisions separately, and runs a recipe job
before its sender returns. The [storage replay](../tools/native_transport/storage_replay.hpp) runs
the task through a failed mount, a failed capacity probe, a successful
remount and a database retry. It checks the original probe error after
the status call changes the platform error, releases the failed card
once and reads the journal through the Rust update owner. A shot and a
pending brew request each defer an overdue flush. The replay observes
the actual flush, checks UI wakes across failed and successful opens,
and samples free stack at the reserve, one byte below it and zero.
It checks the warning count and minimum again after headroom recovers.
A separate cold start
checks all eleven boot checkpoints with capture degraded and SQLite ready.

The [startup tests](../tools/test_internal_ram_buffers.py) interrupt
each reservation and worker launch, retry and check which workers and
buffers survive.

The [resource replay](../tools/native_transport/resource_replay.hpp) runs
the same task against real files in a temporary directory. It checks row
ownership across allocation failure, startup rollback, queue saturation
and mutation of the caller's buffer. Both an active pump and a pending
brew request defer writes. After a remount it verifies tail repair,
failure on a directory in place of a file and both rotation limits.
The same task drains discarded records while unmounted, writes a
capture after remount and returns its JSONL bytes through a queued
range request. A cold start prunes a sparse capture over 100 MiB
before an injected open failure. The [UART test](../tools/test_uart_capture.py) boots fresh processes
with missing, disabled, enabled and malformed settings and a failed
allocation. It fills the ring, fails a setting commit and checks
telemetry and losses after a disable and re-enable. The integrated
replay checks the order of mirrored and generated bytes after the
storage worker writes them to disk. The [active file test](../tools/native_transport/test_active_log_read.cpp)
delays directory size changes until sync and checks incremental reads, failed
sync, queue refusal, full pages, catalog overflow and name collisions.
The [update replay](../tools/native_transport/update_replay.hpp) sends
two batches through the same task while it services a log range, rotates
resource files and restores the database. The release marker straddles the
batches. The test changes the caller's prefix before delivery, checks
partial and final bytes on disk, then requests a fresh candidate readback
alongside a pending recipe query.

The [thermal replay](../tools/test_shot_store.py) checks published
fit parameters against a separate read of the committed record. A separate
[payload test](../tools/test_internal_ram_buffers.py) reuses the whole
job ring during allocation and checks that the late response is freed.
The same replay checks a late pump receipt, a cancelled command, exhausted
capture slots, a busy database, and the final learning count read back
from the stored diagnostic page. The lifecycle test checks the actual
terminal records emitted after both queued and deferred stops. It
changes the pump target after queuing an event and checks that history
has the value at the pump edge. The storage replay injects a second
loss when the snapshot lock is released. The queue test also retries
an old acknowledgement against a newer generation with the same revision.
The [response comparison](../tools/native_transport/compare_responses.cpp)
checks 4,019 byte-for-byte responses and pagination receipts.

The [upload replay](../tools/native_transport/test_usb_ota_poc_receive.cpp)
uses the production receiver and storage worker with a socket pair and
[simulated platform operations](../tools/native_transport/usb_slot_platform.hpp).
It covers a stale queued generation, invalid embedded release, failed
boot selection and confirmation retry after the durable record changes.
The [USB replay](../tools/native_transport/usb_wire_host.hpp) checks
partial writes on both links, a final short block, timeouts, missing
links and retry after a refused cancellation.
The upload replay uses real SD journal files and checks UART interruption,
backup reuse, remount after a corrupt NVS lookup and failed boot marking.
The [recovery replay](../tools/native_transport/test_usb_ota_poc_recovery_profile.cpp)
uses a real slot file and simulated partition. It checks the flash bytes,
failure order, rollback, profile format and work between yields.
An image that fits but needs an erase beyond the partition must leave
flash, the copy profile and the boot selection untouched.
The [boot replay](../tools/native_transport/test_sd_recovery.c) runs the
production recovery entry with simulated board and flash operations.
It covers both boot paths, corrupt authority, failed confirmation, low
stack warnings, interrupted writes and a failed partition readback.
The [boot tests](../tools/native_transport/recovery_boot_witness.inc.h)
also reject confirmation from a different slot and inject failures
at namespace initialization, each write and commit.
The verifier also reads the stamped main image when a bundle is present.

With the [host dependencies](firmware-build.md) installed, run the replay
and lifecycle checks from the repository root.

```sh
python3 -m unittest \
  tools.test_shot_storage_pipeline.ShotStoragePipelineTests.test_machine_runtime_replay_and_storage_boundaries \
  tools.test_native_brew_data_plane tools.test_machine_boot tools.test_shot_store \
  tools.test_ota_batches tools.test_usb_ota_poc tools.test_recovery_image_verifier
```

Each detach schedule prints a `REPLAY` line with the active and selected
revisions, delayed pump acknowledgement, delay in microseconds, final
acknowledged duty, sync failure count and yield read back after reopening
the database.

This tests the integrated path with simulated timing, queues and drivers.
It does not boot the complete machine or restart a real interpreter.

Run the [host and differential checks](firmware-build.md) and
[linked stack checks](rust-stack.md). The host Port A tests inject failures
at driver boundaries and reject transfers after partial teardown. The panic
from `20261212170300` involved a null bus base in the I²C interrupt handler.
The writer remains unidentified. No hardware run has established that the
panic is fixed.

Before release, exercise repeated Port A release and reacquisition, timeouts,
VM restarts, live forwarding, display and database activity during shots,
and OTA interruption and rollback. Record firmware identity, task high-water
marks, internal heap and largest block. Use `tools/profile_runtime.py` with
matched idle and active workloads for whole-cycle and tail latency comparisons.
