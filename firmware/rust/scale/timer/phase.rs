//! Correlate a recorder phase with the pump's current shot before
//! resetting, starting or stopping the Bookoo timer.
#![forbid(unsafe_code)]
use super::{END, Event, Id, NORMAL_BREW, Observer, SHOT_START, START_READY, name};

pub(in crate::scale) struct Phase<'a> {
    pub id: &'a Id,
    pub epoch: u32,
    pub live: bool,
    pub pending: bool,
    pub observed: u64,
    pub shot_start: u64,
    pub preinfusion: bool,
    pub failure: u8,
    pub has_normal: bool,
    pub normal: u64,
    pub has_end: bool,
    pub end: u64,
    pub qualified: bool,
}

impl<'a> Phase<'a> {
    #[cfg(any(
        target_arch = "xtensa",
        feature = "machine-host",
        feature = "timer-probe-host"
    ))]
    pub(super) fn read(
        c: &crate::snapshots::Cycle,
        shot: &'a crate::snapshots::Live,
        drive: &crate::snapshots::DriveTelemetry,
        o: &Observer,
        observed: u64,
    ) -> Self {
        use crate::recorder::constants::{LIVE_IDLE, LIVE_MACHINE};
        let current = shot.phase != LIVE_IDLE;
        let (id, shot_start, has_end, end) = if current {
            (
                &shot.shot_id,
                shot.start_monotonic_us,
                shot.has_machine_end != 0,
                shot.machine_end_us,
            )
        } else {
            let last = &shot.completed;
            (
                &last.shot_id,
                o.shot_start,
                last.available != 0 && last.machine_end_us != 0,
                last.machine_end_us,
            )
        };
        // A committed native start can arrive after cleaning qualification
        // without any provisional shot. Wait for the matching pump before
        // interpreting its preinfusion flag.
        let qualified =
            current && c.native_shot_timer_owned != 0 && c.native_shot_start_us == shot_start;
        let matching = current && drive.shot_active != 0 && name(&drive.shot_id) == name(id);
        let clean = &c.cleaning;
        Self {
            id,
            epoch: c.run.lifecycle_epoch,
            live: shot.phase == LIVE_MACHINE && clean.active == 0 && (!qualified || matching),
            pending: clean.brew_rise_us != 0 && clean.active == 0,
            observed,
            shot_start,
            preinfusion: matching && drive.preinfusion_enabled != 0,
            failure: shot.preinfusion.failure_reason,
            has_normal: shot.preinfusion.has_normal_brew_start_us != 0,
            normal: shot.preinfusion.normal_brew_start_us,
            has_end,
            end,
            qualified,
        }
    }

    pub(in crate::scale) fn apply(self, o: &mut Observer, event: &mut Event) -> bool {
        let Self {
            id,
            epoch,
            live,
            pending,
            observed,
            shot_start,
            preinfusion,
            failure,
            has_normal,
            normal,
            has_end,
            end,
            qualified,
        } = self;
        let Some(key) = name(id) else {
            return false;
        };
        if shot_start == 0 {
            return false;
        }
        if o.active == 0
            || o.epoch != epoch
            || o.shot_start != shot_start
            || name(&o.id) != Some(key)
        {
            *o = Observer {
                epoch,
                shot_start,
                phase_start: 0,
                active: 1,
                reset_sent: 0,
                started: 0,
                ended: 0,
                provisional: 0,
                id: [0; 33],
            };
            crate::snapshots::copy_text(&mut o.id, key);
        }
        if pending {
            o.provisional = 1;
        }
        if o.ended != 0 {
            return false;
        }
        let normal_ready = failure == 0 && has_normal && (shot_start..=observed).contains(&normal);
        if has_end && end != 0 {
            o.ended = 1;
            if o.reset_sent == 0 || (o.started != 0 && end < o.phase_start) {
                return false;
            }
            event.phase = END;
            event.boundary = end;
            event.at = end;
        } else if live && o.reset_sent == 0 {
            if pending || observed == 0 || (o.provisional == 0 && !qualified) {
                return false;
            }
            o.reset_sent = 1;
            event.phase = SHOT_START;
            event.boundary = shot_start;
            event.at = observed.max(shot_start);
            if !preinfusion || normal_ready {
                event.flags = START_READY;
                if preinfusion {
                    event.boundary = normal;
                }
                o.started = 1;
                o.phase_start = event.at;
            }
        } else if live && o.started == 0 && preinfusion && normal_ready {
            o.started = 1;
            o.phase_start = observed;
            event.phase = NORMAL_BREW;
            event.boundary = normal;
            event.at = observed;
        } else {
            return false;
        }
        event.epoch = epoch;
        event.shot_start = shot_start;
        event.id = o.id;
        true
    }
}
