//! The display owner observes machine modes even when the panel sleeps.
//! Consume events while muted so unmuting never replays old audio.
use super::model::{LAST_SHOT_TIMER, SHOT_TIMER};

#[derive(Clone, Copy, Default, PartialEq, Debug)]
#[repr(u8)]
pub(super) enum Cue {
    #[default]
    None,
    Start,
    PreinfusionEnd,
    End,
    Wake,
    Standby,
    SteamStart,
    SteamEnd,
}

#[derive(Default)]
#[repr(C)]
pub(super) struct Audio {
    now: u64,
    received: u64,
    admission: u64,
    extraction: u64,
    epoch: u32,
    timer: u8,
    source: u8,
    pub(super) volume: u8,
    known: bool,
    steam_known: bool,
    steam: bool,
    pub(super) ready: bool,
    pub(super) active: bool,
    pub(super) playing: bool,
}

const _: () = assert!(size_of::<Audio>() == 48);

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
#[inline(never)]
pub(super) fn observe(runtime: &crate::snapshots::Snapshot, view: u8, audio: &mut Audio) {
    // SAFETY: the display worker owns the output and holds the
    // publication lock for the duration of this detached sample.
    super::presentation_adapter::with_lock(|| unsafe {
        crate::machine_adapter::locked(|state| {
            let observation = state.readings.sound(&state.status.shot_live);
            let machine = &state.snapshot;
            audio.timer = machine.timer_state;
            audio.received = machine.sample_rx_us;
            audio.known = observation.known;
            audio.epoch = observation.lifecycle_epoch;
            audio.extraction = observation.normal_brew_start_us;
            audio.steam_known = machine.steam_mode_known != 0;
            audio.steam = machine.steam_mode != 0;
            audio.source = machine.steam_mode_source;
        })
    });
    audio.now = super::presentation_adapter::clock();
    let request = &runtime.native_request;
    audio.admission = if view == super::model::BREW && request.valid != 0 {
        request.admission_us
    } else {
        0
    };
}

pub(super) struct Plan {
    pub adjust: bool,
    pub stop: bool,
    pub cue: Cue,
}

#[derive(Default)]
pub(super) struct Speaker {
    last_admission: u64,
    idle_since: u64,
    epoch: u32,
    power: Option<bool>,
    steam: Option<bool>,
    started: bool,
    running: bool,
    extracted: bool,
}

impl Speaker {
    fn mode(&mut self, audio: &Audio, fresh: bool) -> Cue {
        let on = fresh && audio.timer != 0;
        let steam = (on && audio.steam_known && audio.source != 0).then_some(audio.steam);
        let before = core::mem::replace(&mut self.steam, steam);
        if self.power.replace(on).is_some_and(|was| was != on) {
            return if on { Cue::Wake } else { Cue::Standby };
        }
        // Only a Gicar toggle or an LCC pump exit is an audible event.
        // An assumed brew baseline after a transport gap stays silent.
        match (before, steam, audio.source) {
            (Some(false), Some(true), 2 | 3) => Cue::SteamStart,
            (Some(true), Some(false), 2 | 3) => Cue::SteamEnd,
            _ => Cue::None,
        }
    }

    fn reset(&mut self) {
        self.started = false;
        self.running = false;
        self.extracted = false;
    }

    fn shot(&mut self, audio: &Audio, fresh: bool) -> Cue {
        if !fresh || self.epoch != audio.epoch {
            self.epoch = audio.epoch;
            self.reset();
        }
        if !fresh {
            return Cue::None;
        }
        if audio.admission != 0 && self.last_admission != audio.admission {
            self.last_admission = audio.admission;
            self.started = true;
            self.running = audio.timer == SHOT_TIMER;
            self.extracted = false;
            return Cue::Start;
        }
        if audio.timer == SHOT_TIMER {
            if self.started {
                self.running = true;
                if !self.extracted && audio.extraction != 0 {
                    self.extracted = true;
                    return Cue::PreinfusionEnd;
                }
            }
            return Cue::None;
        }
        // Preheat can begin while the previous shot time is still visible.
        if audio.admission != 0 && !self.running {
            return Cue::None;
        }
        let end = self.running && self.started && audio.timer == LAST_SHOT_TIMER;
        self.reset();
        if end { Cue::End } else { Cue::None }
    }

    pub(super) fn plan(&mut self, audio: &mut Audio) -> Plan {
        let fresh = audio.received != 0
            && audio.received <= audio.now
            && audio.now - audio.received <= 5_000_000;
        let mode = self.mode(audio, fresh);
        let shot = self.shot(audio, fresh && audio.known);
        let (volume, muted) = super::settings::sound();
        let adjust = audio.volume != volume;
        audio.volume = volume;
        let cue = if muted || volume == 0 {
            Cue::None
        } else if mode != Cue::None {
            mode
        } else {
            shot
        };
        let mut stop = audio.active && (muted || volume == 0);

        // PCM reaching DMA precedes audible completion. A sequence of
        // overdue display turns cannot shorten the drain interval.
        if !audio.active || stop || cue != Cue::None || audio.playing {
            self.idle_since = 0;
        } else if self.idle_since == 0 || self.idle_since > audio.now {
            self.idle_since = audio.now;
        } else if audio.now - self.idle_since >= 200_000 {
            self.idle_since = 0;
            stop = true;
        }
        Plan { adjust, stop, cue }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preheat_cancellation_and_epoch_changes_do_not_replay_admission() {
        let mut speaker = Speaker::default();
        let mut audio = Audio {
            now: 1,
            received: 1,
            ..Audio::default()
        };
        for (known, timer, admission, extraction, epoch, expected) in [
            (true, SHOT_TIMER, 0, 0, 1, Cue::None),
            (true, 2, 0, 0, 1, Cue::None),
            (true, LAST_SHOT_TIMER, 10, 0, 1, Cue::Start),
            (true, LAST_SHOT_TIMER, 10, 0, 1, Cue::None),
            (true, SHOT_TIMER, 10, 0, 1, Cue::None),
            (true, SHOT_TIMER, 10, 20, 1, Cue::PreinfusionEnd),
            (true, SHOT_TIMER, 10, 20, 1, Cue::None),
            (true, LAST_SHOT_TIMER, 0, 20, 1, Cue::End),
            (true, LAST_SHOT_TIMER, 0, 20, 1, Cue::None),
            (true, LAST_SHOT_TIMER, 30, 0, 1, Cue::Start),
            (true, LAST_SHOT_TIMER, 0, 0, 1, Cue::None),
            (true, 2, 0, 0, 1, Cue::None),
            (true, 2, 40, 0, 1, Cue::Start),
            (false, SHOT_TIMER, 40, 0, 1, Cue::None),
            (true, SHOT_TIMER, 40, 0, 1, Cue::None),
            (true, LAST_SHOT_TIMER, 0, 0, 1, Cue::None),
            (true, 2, 50, 0, 1, Cue::Start),
            (true, SHOT_TIMER, 50, 0, 2, Cue::None),
            (true, LAST_SHOT_TIMER, 0, 0, 2, Cue::None),
            (false, 2, 60, 0, 2, Cue::None),
        ] {
            // Losing the shot identity while the panel still has a
            // fresh machine sample must not replay an old admission.
            audio.known = known;
            audio.timer = timer;
            audio.admission = admission;
            audio.extraction = extraction;
            audio.epoch = epoch;
            let plan = speaker.plan(&mut audio);
            assert_eq!(plan.cue, expected);
            assert_eq!(plan.adjust, audio.now == 1);
            assert!(!plan.stop);
            audio.now += 1;
        }
    }
}
