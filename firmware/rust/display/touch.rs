//! The touch task consumes a press that wakes the screen until all fingers
//! lift. A rotation in the middle of a gesture has the same release fence.
#![forbid(unsafe_code)]
use super::rotation::Geometry;
use crate::snapshots::{TouchBatch, TouchEvent, TouchTurn};

include!(concat!(env!("OUT_DIR"), "/touch_commands.rs"));

type Service = extern "C" fn(u8, &mut TouchTurn) -> i32;

#[repr(C)]
pub struct Driver {
    service: Service,
}

#[inline(never)]
extern "C" fn invoke(service: Service, command: u8, turn: &mut TouchTurn) -> i32 {
    service(command, turn)
}

#[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
pub(super) fn run(driver: &Driver) {
    let mut turn = TouchTurn::EMPTY;
    let service = driver.service;
    invoke(service, OPEN, &mut turn);
    let mut first = true;
    let mut contact = false;
    let mut suppress = false;
    loop {
        if invoke(service, WAIT, &mut turn) < 0 {
            return;
        }
        match super::rotation_adapter::poll() {
            0 => continue,
            PAUSED => {
                suppress |= contact;
                while super::rotation_adapter::poll() == PAUSED {
                    invoke(service, PAUSE, &mut turn);
                }
                continue;
            }
            _ => {}
        }
        invoke(service, SAMPLE, &mut turn);
        if first {
            first = false;
            invoke(service, FIRST, &mut turn);
        }
        contact = turn.event.touch_count != 0;
        let wake = super::handoff::sleeping() && contact && turn.event.was_pressed != 0;
        if wake || turn.event.center_button != 0 {
            super::handoff::press();
        }
        suppress |= wake;
        if !contact {
            suppress = false;
        } else if !suppress
            && (turn.event.touch_count > 1
                || turn.event.pressed != 0
                || turn.event.was_released != 0)
        {
            turn.event.at_us = super::presentation_adapter::clock();
            commit(&turn.event);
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
