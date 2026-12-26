//! Wake windows and redraw decisions for the retained panel. Only a
//! successful render acknowledges an overlay or replaces a layout.
#![forbid(unsafe_code)]
use super::Input;

#[cfg_attr(test, derive(Debug))]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Reason {
    Idle,
    Uart,
    Manual,
    Ota,
    Restoring,
    #[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
    KeptAwake,
}

#[derive(Default)]
pub(super) struct Display {
    awake_until: u64,
    generation: u32,
    stale: bool,
    has_layout: bool,
    overlay: bool,
}

const _: () = assert!(size_of::<Display>() <= 16 && align_of::<Display>() <= 8);

#[cfg_attr(test, derive(Debug))]
#[derive(PartialEq, Eq)]
pub(super) enum Draw {
    IfChanged,
    CompareSignature,
    Redraw,
    Overlay,
}

pub(super) struct Plan {
    pub(super) reason: Reason,
    pub(super) draw: Draw,
    pub(super) manual: bool,
}

impl Display {
    pub(super) fn plan(&mut self, snapshot: &Input) -> Plan {
        let idle = u64::from(snapshot.idle_ms) * 1000;
        if snapshot.button {
            self.awake_until = snapshot.now.saturating_add(idle);
        }
        let requested = snapshot.requested_until > snapshot.now;
        if requested {
            self.awake_until = self.awake_until.max(snapshot.requested_until);
        }
        let manual = requested || snapshot.button;
        let reason = if snapshot.overlay {
            Reason::Ota
        } else if self.overlay {
            Reason::Restoring
        } else if snapshot.now < self.awake_until {
            Reason::Manual
        } else if snapshot.uart != 0 && snapshot.now.saturating_sub(snapshot.uart) <= idle {
            Reason::Uart
        } else {
            Reason::Idle
        };

        let draw = if snapshot.overlay {
            Draw::Overlay
        } else if self.overlay
            || !self.has_layout
            || !snapshot.awake
            || manual
            || snapshot.stale != self.stale
        {
            Draw::Redraw
        } else if self.generation != snapshot.generation {
            Draw::CompareSignature
        } else {
            Draw::IfChanged
        };
        Plan {
            reason,
            draw,
            manual,
        }
    }

    pub(super) fn layout_applied(&mut self, generation: u32, stale: bool) {
        self.generation = generation;
        self.has_layout = true;
        self.stale = stale;
        self.overlay = false;
    }

    pub(super) fn overlay_presented(&mut self) {
        self.overlay = true;
    }

    pub(super) fn rotated(&mut self) {
        self.has_layout = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uart_button_and_requested_wake_have_distinct_expiry_boundaries() {
        let mut display = Display::default();
        let mut input = Input {
            now: 30_000_100,
            uart: 100,
            idle_ms: 30_000,
            awake: true,
            ..Input::default()
        };
        assert_eq!(display.plan(&input).reason, Reason::Uart);
        input.now += 1;
        assert_eq!(display.plan(&input).reason, Reason::Idle);
        input.requested_until = input.now + 1;
        let requested = display.plan(&input);
        assert!(requested.manual && requested.reason == Reason::Manual);
        input.now += 1;
        let expired = display.plan(&input);
        assert!(!expired.manual && expired.reason == Reason::Idle);

        input.button = true;
        assert!(display.plan(&input).manual);
        input.button = false;
        input.now += 29_999_999;
        assert_eq!(display.plan(&input).reason, Reason::Manual);
        input.now += 1;
        assert_eq!(display.plan(&input).reason, Reason::Idle);
    }

    #[test]
    fn busy_layout_keeps_overlay_restoration_pending_until_commit() {
        let mut display = Display::default();
        let mut input = Input {
            now: 100,
            generation: 7,
            overlay: true,
            awake: true,
            ..Input::default()
        };
        let active = display.plan(&input);
        assert_eq!((active.reason, active.draw), (Reason::Ota, Draw::Overlay));
        display.overlay_presented();
        input.overlay = false;
        // First acquisition fails. Planning alone cannot consume the redraw.
        for _ in 0..2 {
            let restore = display.plan(&input);
            assert_eq!(
                (restore.reason, restore.draw),
                (Reason::Restoring, Draw::Redraw)
            );
        }
        display.layout_applied(input.generation, false);
        let restored = display.plan(&input);
        assert_eq!(
            (restored.reason, restored.draw),
            (Reason::Idle, Draw::IfChanged)
        );
        input.generation += 1;
        assert_eq!(display.plan(&input).draw, Draw::CompareSignature);
        input.stale = true;
        assert_eq!(display.plan(&input).draw, Draw::Redraw);
        input.stale = false;
        display.rotated();
        assert_eq!(display.plan(&input).draw, Draw::Redraw);
    }
}
