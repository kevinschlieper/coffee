//! Apply a detached request from the display task. Neither the UI
//! mutex nor the data-plane lock is held during a panel operation.
#![forbid(unsafe_code)]
use super::{Operation::*, Panel};
use crate::display::{
    rotation::{Geometry, Token},
    rotation_adapter,
};

#[derive(Default)]
#[repr(C)]
pub(super) struct Turn {
    generation: u32,
    requested: u8,
    previous: u8,
    pub(super) touch: bool,
    width: i32,
    height: i32,
}

impl Turn {
    pub(super) fn prepare(&mut self) {
        self.requested = crate::display::rotation_adapter::initial();
    }

    pub(super) fn opened(&self) -> bool {
        crate::display::rotation_adapter::open(self.requested, self.width, self.height)
    }
}

impl Panel<'_> {
    pub(super) fn orient(&mut self) -> Option<bool> {
        let (view, touch) = rotation_adapter::inspect();
        self.turn.orientation.touch = touch;
        if !view.pending || (touch && !view.paused) {
            return Some(false);
        }
        if !crate::display::mailbox_adapter::ready_for_rotation()
            || !self.replace_canvas(view.requested)?
        {
            return Some(false);
        }
        super::super::capture_adapter::rotate(self.turn.orientation.generation);
        self.perform(PushBlank)?;
        crate::wake_adapter::ui();
        Some(true)
    }

    fn replace_canvas(&mut self, token: Token) -> Option<bool> {
        // The touch worker may have started or the workspace may have
        // replaced the token while we were acquiring the UI lock.
        let Some(previous) = rotation_adapter::begin(token) else {
            return Some(false);
        };
        self.turn.orientation.requested = token.rotation;
        self.turn.orientation.previous = previous;
        self.perform(Configure)?;
        let turn = &self.turn.orientation;
        let wanted = Geometry::new(turn.requested, 0);
        let valid =
            turn.width == i32::from(wanted.width) && turn.height == i32::from(wanted.height);
        if valid {
            self.perform(Allocate)?;
        }
        if valid && self.turn.result {
            self.perform(Clear)?;
            if let Some(generation) = rotation_adapter::finish(token, true) {
                self.turn.orientation.generation = generation;
                return Some(true);
            }
        }
        // Recover the last committed geometry, even if a newer
        // request arrived during allocation. The completion token
        // belongs to the failed operation until completion publishes it.
        self.perform(Restore)?;
        let turn = &mut self.turn.orientation;
        let old = Geometry::new(turn.previous, 0);
        turn.width = i32::from(old.width);
        turn.height = i32::from(old.height);
        self.perform(Allocate)?;
        let _ = rotation_adapter::finish(token, false);
        Some(false)
    }
}
