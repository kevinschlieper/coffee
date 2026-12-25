//! One consumer owns both partial prefixes, the recorder, meter, shot
//! clock and publication scratch. No borrowed capture survives a turn.
#![forbid(unsafe_code)]
use super::{
    CaptureTurn, Cycle, Inlet, Live, PressureStatus, Record, Recording, RxFrame, Signals, Status,
    StopInput, StopRun, constants::*,
};
use crate::{
    brew::input::coffee_brew_steam_pump_exit_suppressed,
    ingress::{Channel, Frames},
    meter::Meter,
    scale::timer::Observer,
};

// Only the single-threaded host fixtures inspect this layout. Their
// opaque, generously sized recorder slot must remain the final field.
#[cfg_attr(not(target_arch = "xtensa"), repr(C))]
pub(crate) struct State {
    pub(super) meter: Meter,
    frames: Frames,
    frame: RxFrame,
    thermal_status: Status,
    thermal_flow: Inlet,
    timer: Observer,
    pub(super) input: Signals,
    pub(super) cycle: Cycle,
    live: Live,
    stop: StopInput,
    pressure: PressureStatus,
    snapshot: super::MachineSnapshot,
    pub(super) recording: Recording,
}

fn publish_frame(_frame: &RxFrame, _channel: Channel, _record: Option<&Record>) {
    #[cfg(any(target_arch = "xtensa", feature = "machine-events-host"))]
    crate::transport::capture::events_adapter::coffee_machine_event_frame(
        _frame,
        _channel as u8,
        _record,
    );
}

impl State {
    pub(super) fn reset_transport(&mut self, at: u64) {
        self.frames.discard(&mut self.frame);
        self.meter.reset_transport(at);
    }

    pub(super) fn stale(&mut self, at: u64) -> bool {
        if !self
            .cycle
            .stale_gap(&mut self.input, &mut self.recording.recorder, at)
        {
            return false;
        }
        self.reset_transport(at);
        true
    }

    fn expire(&mut self, at: u64) {
        if self.stale(at) {
            self.cycle.stale(&mut self.input);
        }
    }

    pub(super) fn dropped(&mut self, dropped: u32, at: u64) -> bool {
        #[cfg(any(target_arch = "xtensa", feature = "machine-events-host"))]
        let lost = dropped.wrapping_sub(self.cycle.telemetry_dropped_seen);
        if !self
            .cycle
            .dropped(&mut self.input, &mut self.recording.recorder, dropped, at)
        {
            return false;
        }
        #[cfg(any(target_arch = "xtensa", feature = "machine-events-host"))]
        crate::transport::capture::events_adapter::gap(lost, at);
        self.reset_transport(at);
        true
    }

    pub(super) fn boundary(&mut self, at: u64, run: &StopRun) -> bool {
        let rec = &mut self.recording.recorder;
        // A passive stock shot belongs to the UART run. Replacing the
        // client revokes its stop inputs and discards all partial frames,
        // but cannot end the recording or change the shot's recipe.
        if self.cycle.run.uart_active != 0
            && run.uart_active != 0
            && self.cycle.run.run_generation == run.run_generation
            && self.cycle.native_shot_timer_owned == 0
            && rec.owner_managed == 0
        {
            self.cycle.run = *run;
            self.cycle.egress_used = 0;
            self.cycle.reset_edges(&mut self.input);
            self.input = Signals {
                telemetry_gap_generation: self
                    .input
                    .telemetry_gap_generation
                    .wrapping_add(1)
                    .max(1),
                cleaning_shot_id: self.input.cleaning_shot_id,
                ..Signals::EMPTY
            };
            self.frames.discard(&mut self.frame);
            rec.parser.reset();
            return false;
        }
        self.cycle
            .new_run(&mut self.input, &mut self.recording.recorder, at, run);
        // The first queued observation can predate our wake. Re-arm from
        // admission, without crossing a newer capture loss or stale gap.
        let cutoff = if run.run_active != 0 {
            self.meter.view.steam_rearm_after_us.max(run.admission_us)
        } else {
            at
        };
        self.reset_transport(cutoff);
        self.meter.reset_heat(cutoff);
        true
    }

    pub(super) fn loss(&mut self, at: u64) {
        self.cycle
            .transport_loss(&mut self.input, &mut self.recording.recorder, at);
        self.reset_transport(at);
    }

    pub(super) fn steam_button(&mut self, pressed: bool, at: u64) -> bool {
        if !self.meter.button(pressed, at) {
            return false;
        }
        self.recording
            .recorder
            .native_close_thermal_recovery(at, THERMAL_CLOSE_STEAM);
        true
    }

    pub(super) fn pump_command(&mut self, active: bool, at: u64) -> bool {
        self.meter.pump(
            active,
            coffee_brew_steam_pump_exit_suppressed(Some(&self.input), at),
            at,
        )
    }

    pub(super) fn gicar(&mut self, f: &RxFrame, at: u64, record: Option<&Record>) -> bool {
        publish_frame(f, Channel::Gicar, record);
        if !f.sensor.is_finite() {
            return false;
        }
        self.expire(at);
        self.steam_button(f.steam != 0, at);
        self.cycle.receive(
            &mut self.input,
            &mut self.recording.recorder,
            f,
            at,
            &self.meter.view,
        );
        true
    }

    pub(super) fn lcc(
        &mut self,
        f: &RxFrame,
        at: u64,
        record: Option<&Record>,
        clock: impl Fn() -> u64,
    ) {
        let now = if self.cycle.shot_started_us != 0 && self.cycle.native_shot_timer_owned == 0 {
            clock()
        } else {
            0
        };
        self.cycle.lcc(
            &mut self.input,
            &self.recording.recorder,
            record,
            f,
            at,
            now,
            self.meter.view.steam_mode != 0,
        );
        if f.ready != 0 {
            publish_frame(f, Channel::Lcc, record);
            self.pump_command(f.pump != 0, at);
            self.meter.heater(f.heater != 0, at);
        }
    }

    pub(super) fn feed(
        &mut self,
        channel: Channel,
        mut bytes: &[u8],
        at: u64,
        record: Option<&Record>,
        clock: impl Fn() -> u64,
    ) {
        if at < self.meter.view.steam_rearm_after_us {
            self.frames.discard(&mut self.frame);
            return;
        }
        self.expire(at);
        while !bytes.is_empty() {
            self.frames.next(&mut self.frame, at, bytes, channel);
            let frame = self.frame;
            // A rejected or fragmented LCC command can still invalidate
            // the prior output. A partial reply has no sensor observation.
            match channel {
                Channel::Lcc => self.lcc(&frame, at, record, &clock),
                Channel::Gicar if frame.ready != 0 => {
                    self.gicar(&frame, at, record);
                }
                _ => return,
            }
            if frame.ready == 0 || frame.used == 0 {
                return;
            }
            let Some(rest) = bytes.get(usize::from(frame.used)..) else {
                return;
            };
            bytes = rest;
        }
    }

    pub(super) fn egress(&mut self, r: &Record, clock: impl Fn() -> u64) {
        let at = if r.tx_fifo_enqueued_us != 0 {
            r.tx_fifo_enqueued_us
        } else if r.rx_read_us != 0 {
            r.rx_read_us
        } else {
            clock()
        };
        if r.rx_read_us == 0 {
            self.expire(at);
        }
        self.cycle
            .egress(&mut self.input, &mut self.recording.recorder, r, at);
    }

    pub(super) fn capture(&mut self, r: &Record, clock: impl Fn() -> u64) {
        let mut turn = CaptureTurn::EMPTY;
        if self.cycle.cleaning.active != 0 || r.rx_read_us == 0 {
            turn.now_us = clock();
        }
        self.cycle
            .route(&mut self.input, &mut self.recording.recorder, r, &mut turn);
        if turn.stop_gap != 0 {
            self.loss(clock());
        }
        if turn.gap != 0 {
            self.cycle
                .gap(&mut self.input, &mut self.recording.recorder, clock());
        }
        let source = (turn.attach != 0).then_some(r);
        let length = usize::from(r.length);
        if turn.gicar != 0
            && let Some(data) = r.bytes.get(..length)
        {
            self.feed(Channel::Gicar, data, turn.at_us, source, &clock);
        }
        if turn.egress != 0 {
            self.egress(r, &clock);
        }
        if turn.lcc != 0 {
            if turn.finished != 0 {
                self.frames.discard(&mut self.frame);
            }
            let bytes = if turn.use_output != 0 {
                &r.output_bytes
            } else {
                &r.bytes
            };
            if let Some(data) = bytes.get(..length) {
                self.feed(Channel::Lcc, data, turn.at_us, source, &clock);
            }
            if turn.original != 0 {
                self.input.original_lcc_known = 1;
                self.input.original_pump = turn.pump;
                self.input.original_valve = turn.valve;
                self.input.original_lcc_rx_us = turn.at_us;
            }
        }
    }
}

#[cfg(any(
    target_arch = "xtensa",
    feature = "machine-host",
    feature = "timer-probe-host"
))]
impl State {
    // The projected drive and candidate stop sample are detached. Recheck
    // the run on commit, even if a restart reused the same generation.
    #[inline(never)]
    pub(crate) fn publish_live(&mut self, clock: impl Fn() -> u64) {
        use super::{Backlog, DriveTelemetry, StopSample};
        use crate::pump::state::Access;
        let rec = &mut self.recording.recorder;
        let mut scale = StopSample::EMPTY;
        let mut backlog = Backlog::EMPTY;
        self.cycle
            .publish_live(rec, &mut self.live, &mut scale, &mut backlog);
        let at = clock();
        let stopped = self
            .cycle
            .machine_stop(&self.input, self.live.start_monotonic_us);
        let mut drive = DriveTelemetry::EMPTY;
        let sampled = if scale.valid != 0 { clock() } else { 0 };
        Access::enter().sample_drive(
            &self.cycle,
            &self.live,
            &self.input,
            at,
            &mut self.pressure,
            &mut drive,
        );
        crate::pressure::coffee_pressure_status_refresh(Some(&mut self.pressure), at);
        rec.progress(&drive, &mut self.live);
        let run = &self.cycle.run;
        self.stop = StopInput::EMPTY;
        let valid = self
            .stop
            .prepare(run, &self.input, &self.live, &drive, &scale);
        let wake = Access::enter().commit_live(
            &self.input,
            &self.live,
            at,
            &self.pressure,
            &scale,
            stopped,
            &drive,
            &backlog,
            valid.then_some(&mut self.stop),
            run,
            sampled,
        );
        if wake {
            crate::wake_adapter::control();
        }
        crate::scale::timer_adapter::coffee_cycle_timer(
            &mut self.timer,
            &self.cycle,
            &self.live,
            &drive,
            at,
        );
    }
}

#[cfg(any(
    target_arch = "xtensa",
    all(feature = "machine-events-host", feature = "pump-host")
))]
impl State {
    pub(super) fn readiness(&mut self, at: u64) {
        #[cfg(not(any(target_arch = "xtensa", feature = "machine-host")))]
        use super::telemetry_fixture::coffee_ble_output_stop_snapshot;
        #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
        use crate::scale::coffee_ble_output_stop_snapshot;
        let mut scale = super::Scale::EMPTY;
        if at != 0 && coffee_ble_output_stop_snapshot(&mut scale) {
            self.recording.recorder.readiness(&scale, at);
        }
    }

    pub(super) fn synchronize(&mut self, clock: impl FnOnce() -> u64) {
        let epoch = self.cycle.run.lifecycle_epoch;
        if crate::brew::observation_changed(epoch) {
            let run = crate::pump::state::Access::enter().run();
            if run.lifecycle_epoch != epoch {
                let at = clock();
                if self.boundary(at, &run) {
                    self.readiness(at);
                }
            }
        }
    }

    // Drop both short guards before emitting any thermal record.
    #[inline(never)]
    pub(super) fn sample_thermal(&mut self, now: u64, offset: f32) {
        if now == 0 {
            return;
        }
        let mut sample = super::ThermalReading {
            at_us: now,
            display_offset_c: offset,
            ..super::ThermalReading::EMPTY
        };
        #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
        crate::brew::copy_status(&mut self.thermal_status);
        crate::pump::state::Access::enter().thermal(&mut self.thermal_flow, &mut sample);
        sample.observe(
            &mut self.cycle,
            &mut self.input,
            &mut self.recording.recorder,
            &self.thermal_status,
            &self.meter.view,
            &self.thermal_flow,
        );
    }

    #[inline(never)]
    pub(crate) fn publish(&mut self, now: u64) {
        use crate::pump::state::Access;
        if self.stale(now) && self.cycle.powered != 0 {
            self.cycle.stale(&mut self.input);
        }
        self.cycle.cleaning.age(now);
        let (brew, steam) = Access::enter().targets();
        let (target, offset, active) = crate::temperature::profile(
            brew,
            steam,
            self.meter.view.steam_mode_known != 0,
            self.meter.view.steam_mode != 0,
        );
        let value = if self.cycle.sensor_c.is_finite() {
            self.cycle.sensor_c - offset
        } else {
            f32::NAN
        };
        self.meter.prune(now);
        self.sample_thermal(now, offset);
        self.meter.sample(now, self.cycle.last_frame_us, value);

        // Keep the entire detached snapshot in task memory, including the
        // graph arrays. Unused graph tails must not leak the previous epoch.
        let snapshot = &mut self.snapshot;
        *snapshot = super::MachineSnapshot::EMPTY;
        snapshot.temperature_c = value;
        snapshot.target_temperature_c = brew;
        snapshot.steam_target_temperature_c = steam;
        snapshot.effective_target_temperature_c = target;
        snapshot.display_offset_c = offset;
        snapshot.steam_mode = active.into();
        snapshot.publish(&self.cycle, &mut self.input, &self.meter.view, now);
        let reset =
            Access::enter().publish_snapshot(snapshot, &self.input, self.cycle.powered_at_us);
        if reset {
            #[cfg(any(target_arch = "xtensa", feature = "pump-api-host"))]
            crate::control::brew::cancel_prime();
            #[cfg(not(any(target_arch = "xtensa", feature = "pump-api-host")))]
            super::telemetry_fixture::coffee_uart_startup_prime_cancel();
            crate::pump::state::notify_worker();
        }
    }
}
