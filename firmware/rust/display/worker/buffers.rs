//! Synchronous loans from the platform workspace. No reference into
//! the detached projection, layout or canvas outlives its panel borrow.
use super::{Panel, canvas, compose_adapter, mailbox_adapter, projection_adapter};

impl super::Driver {
    pub(super) fn invoke(
        self,
        workspace: crate::Context,
        turn: &mut super::Exchange,
    ) -> crate::Context {
        #[cfg(not(target_arch = "xtensa"))]
        return (self.service)(workspace, turn);

        #[cfg(target_arch = "xtensa")]
        {
            unsafe extern "C" {
                fn coffee_panel_service(
                    workspace: crate::Context,
                    turn: &mut super::Exchange,
                ) -> crate::Context;
            }
            // SAFETY: Panel owns the workspace and lends it synchronously.
            // Startup uses a null workspace, abort lends a Failure instead.
            unsafe { coffee_panel_service(workspace, turn) }
        }
    }
}

impl Panel<'_> {
    // Allocate lends the worker independent, initialized PSRAM buffers.
    // No reference crosses a service call or outlives the panel workspace.
    pub(super) fn projection(&mut self) -> Option<&mut crate::snapshots::DisplayProjection> {
        unsafe { self.turn.projection.as_mut() }
    }

    pub(super) fn sample_sound(&mut self) -> Option<()> {
        // SAFETY: projection belongs to this task. The audio exchange
        // does not overlap its detached snapshot.
        let projection = unsafe { self.turn.projection.as_ref()? };
        super::sound::observe(
            &projection.input,
            projection.frame.view,
            &mut self.turn.audio,
        );
        Some(())
    }

    pub(super) fn refresh(&mut self) -> Option<()> {
        let network = self.turn.network;
        if network.is_null() {
            return None;
        }
        // SAFETY: network is the driver's separate wifi_ap_record_t buffer.
        unsafe { projection_adapter::coffee_display_refresh(self.projection()?, network) };
        Some(())
    }

    pub(super) fn invalidate_layout(&mut self) {
        // SAFETY: called during replacement while the UI mutex excludes
        // publishers, or when the mailbox is unavailable.
        unsafe { mailbox_adapter::coffee_layout_invalidate_locked() }
    }

    pub(super) fn acquire(&mut self) -> Option<u32> {
        // SAFETY: only this worker writes its detached layout.
        let layout = unsafe { self.turn.layout.as_mut()? };
        mailbox_adapter::coffee_layout_snapshot(layout).then_some(layout.generation)
    }

    pub(super) fn render(&mut self, paint: bool) -> Option<u64> {
        // SAFETY: the model and layout were detached before this call.
        // Scratch and the active canvas do not overlap either buffer.
        let turn = &mut self.turn;
        let projection = unsafe { turn.projection.as_ref()? };
        let layout = unsafe { turn.layout.as_ref()? };
        let scratch = unsafe { turn.scratch.as_mut()? };
        let surface = if paint {
            Some(unsafe { turn.surface.as_mut()? })
        } else {
            None
        };
        let commands = layout.commands.get(..usize::from(layout.count))?;
        Some(compose_adapter::render(
            projection,
            scratch,
            commands,
            Some(&layout.graph),
            surface,
            turn.input.stale,
        ))
    }

    pub(super) fn refresh_update(&mut self) {
        // SAFETY: Inputs provides separate, aligned PSRAM slots for the
        // detached record and the display update. The first field of
        // repr(C) Update is the status output. Its canvas is initialized
        // by the driver. Expose the pair only after a successful write.
        let valid = unsafe {
            let out = self
                .turn
                .update
                .cast::<core::mem::MaybeUninit<crate::snapshots::UploadStatus>>();
            match (out.as_mut(), self.turn.update_record.as_mut()) {
                (Some(status), Some(record)) => crate::ota::display_status(status, record),
                _ => false,
            }
        };
        if !valid {
            self.turn.update = core::ptr::null_mut();
        }
    }

    // The port lends this task-private PSRAM slot until the next
    // refresh. End the borrow before every driver operation.
    pub(super) fn update(&mut self) -> Option<&mut canvas::update::Update<'static>> {
        // SAFETY: null denotes no OTA snapshot. Otherwise this slot belongs
        // to the display workspace and contains a detached status and canvas.
        unsafe { self.turn.update.as_mut() }
    }
}
