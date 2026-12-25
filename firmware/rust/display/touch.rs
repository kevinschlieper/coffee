//! The touch task consumes a press that wakes the screen until all fingers
//! lift. A rotation in the middle of a gesture has the same release fence.
#![forbid(unsafe_code)]
use super::rotation::Geometry;
use crate::snapshots::{TouchBatch, TouchEvent};

include!(concat!(env!("OUT_DIR"), "/touch_limits.rs"));

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
pub(super) fn run() {
    use super::{rotation::Sampling, touch_adapter as io};

    const PERIOD_MS: u32 = 20;
    io::milestone(c"touch_task_enter", c"enter");
    let mut last = io::ticks();
    let mut first = true;
    let mut contact = false;
    let mut suppress = false;
    while io::delay(&mut last, PERIOD_MS) {
        match super::rotation_adapter::poll() {
            Sampling::Waiting => continue,
            Sampling::Paused => {
                suppress |= contact;
                while super::rotation_adapter::poll() == Sampling::Paused {
                    io::pause(PERIOD_MS);
                }
                continue;
            }
            Sampling::Ready => {}
        }
        let mut sample = crate::snapshots::TouchSample::EMPTY;
        io::sample(&mut sample);
        if first {
            first = false;
            io::milestone(c"touch_first_sample_returned", c"ok");
        }
        contact = sample.touch_count != 0;
        let wake = super::handoff::sleeping() && contact && sample.was_pressed != 0;
        if wake || sample.center_button != 0 {
            super::handoff::press();
        }
        suppress |= wake;
        if !contact {
            suppress = false;
        } else if !suppress
            && (sample.touch_count > 1 || sample.pressed != 0 || sample.was_released != 0)
        {
            commit(&TouchEvent {
                at_us: super::presentation_adapter::clock(),
                sample,
                ..TouchEvent::EMPTY
            });
        }
    }
}

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
pub(super) fn commit(event: &TouchEvent) {
    if super::rotation_adapter::store(event) {
        crate::wake_adapter::ui();
    }
}

pub(super) struct History {
    newest: u32,
    pub(super) overwritten: u32,
    head: u8,
    count: u8,
    events: [TouchEvent; CAPACITY],
}

impl History {
    pub(super) const NEW: Self = Self {
        newest: 0,
        overwritten: 0,
        head: 0,
        count: 0,
        events: [TouchEvent::EMPTY; CAPACITY],
    };

    pub(super) fn discard(&mut self) {
        self.head = 0;
        self.count = 0;
    }

    #[cfg(any(target_arch = "xtensa", feature = "machine-host"))]
    pub(super) fn reset(&mut self) {
        self.discard();
        self.newest = 0;
        self.overwritten = 0;
    }

    #[inline(never)]
    pub(super) fn push(&mut self, event: &TouchEvent, geometry: Geometry) -> bool {
        if self.newest >= u32::MAX - 1 {
            return false;
        }
        let capacity = self.events.len();
        if self.count as usize == capacity {
            self.head = ((self.head as usize + 1) % capacity) as u8;
            self.count -= 1;
            self.overwritten = self.overwritten.wrapping_add(1);
        }
        let index = (self.head as usize + self.count as usize) % capacity;
        self.events[index] = *event;
        self.newest += 1;
        self.events[index].sequence = self.newest;
        self.events[index].display_rotation = geometry.rotation;
        self.events[index].display_geometry_generation = geometry.generation;
        self.count += 1;
        true
    }

    #[inline(never)]
    pub(super) fn read(
        &self,
        after: u32,
        limit: u8,
        geometry: Geometry,
        batch: &mut TouchBatch,
    ) -> bool {
        let Some(slots) = batch
            .events
            .get_mut(..limit as usize)
            .filter(|s| !s.is_empty())
        else {
            return false;
        };
        batch.display_rotation = geometry.rotation;
        batch.display_geometry_generation = geometry.generation;
        batch.display_width = geometry.width;
        batch.display_height = geometry.height;
        batch.newest_sequence = self.newest;
        let capacity = self.events.len();
        if self.count != 0 {
            let oldest = self.events[self.head as usize % capacity].sequence;
            batch.lost = oldest.saturating_sub(after).saturating_sub(1);
        }
        let mut next = slots.iter_mut();
        for offset in 0..(self.count as usize).min(capacity) {
            let event = &self.events[(self.head as usize + offset) % capacity];
            if event.sequence > after {
                let Some(slot) = next.next() else {
                    break;
                };
                *slot = *event;
                batch.count += 1;
            }
        }
        true
    }
}
