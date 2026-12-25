//! The display driver constructs its canvas and Wi-Fi record in the
//! allocation prefix. Only this Rust owner interprets the zeroed tail.
use super::{
    Owner, Panel, canvas, capture_adapter, compose_adapter, mailbox_adapter, model,
    projection_adapter,
};
use crate::snapshots::{DisplayLayout, DisplayProjection, DisplayScratch, UploadStatus};
use core::{ffi::c_void, mem::MaybeUninit, ptr::NonNull};

// M5 returns three disjoint regions. Consume the Rust allocation exactly
// once. Borrow the Wi-Fi and canvas regions only between driver calls.
#[repr(C)]
#[derive(Default)]
pub(super) struct Resources {
    // The driver only knows the byte count and returns untyped PSRAM.
    storage: Option<NonNull<c_void>>,
    network: Option<NonNull<c_void>>,
    surface: Option<NonNull<canvas::Canvas<'static>>>,
}

impl Resources {
    pub(super) fn has_storage(&self) -> bool {
        self.storage.is_some()
    }
}

pub(super) struct Buffers {
    pub(super) projection: DisplayProjection,
    layout: DisplayLayout,
    scratch: DisplayScratch,
    record: crate::ota::DisplayRecord,
    status: MaybeUninit<UploadStatus>,
    observed: bool,
}

const _: () = assert!(size_of::<Buffers>() <= u16::MAX as usize && align_of::<Buffers>() <= 8);
pub(super) const SIZE: u16 = size_of::<Buffers>() as u16;

impl super::Driver {
    pub(super) fn invoke(
        self,
        workspace: crate::Context,
        turn: &mut super::Turn,
    ) -> crate::Context {
        #[cfg(not(target_arch = "xtensa"))]
        return (self.service)(workspace, &mut turn.io);

        #[cfg(target_arch = "xtensa")]
        {
            unsafe extern "C" {
                fn coffee_panel_service(
                    workspace: crate::Context,
                    turn: &mut super::Exchange,
                ) -> crate::Context;
            }
            // SAFETY: Panel owns the workspace and lends it synchronously.
            // Startup and abort use a null workspace.
            unsafe { coffee_panel_service(workspace, &mut turn.io) }
        }
    }
}

impl Panel<'_> {
    pub(super) fn run(&mut self) {
        // SAFETY: Open reserved SIZE zeroed bytes, aligned to eight, after
        // the driver object. Projection, layout, scratch and record contain
        // only numeric storage and unions. Zero is also a valid false flag.
        // Consume the sole pointer before the next driver call. The display
        // task retains this allocation for the rest of its lifetime.
        let Some(slot) = self.turn.io.resources.storage.take() else {
            return;
        };
        let buffers = unsafe { slot.cast::<Buffers>().as_mut() };
        model::initialize(&mut buffers.projection.model);
        let mut owner = Owner::default();
        while owner.cycle(self, buffers).is_some() {}
    }

    pub(super) fn refresh(&mut self, projection: &mut DisplayProjection) -> Option<()> {
        let network = self.turn.io.resources.network?.as_ptr();
        // SAFETY: network is the driver's separate wifi_ap_record_t buffer.
        unsafe { projection_adapter::coffee_display_refresh(projection, network) };
        Some(())
    }

    pub(super) fn surface(&mut self) -> Option<&mut canvas::Canvas<'static>> {
        // SAFETY: Allocate supplies a surface over the task's private sprite.
        // This borrow ends before any operation on the driver.
        Some(unsafe { self.turn.io.resources.surface.as_mut()?.as_mut() })
    }

    pub(super) fn capture(&mut self) -> Option<()> {
        // SAFETY: the display is the exclusive owner of this workspace.
        // The driver reads its canvas synchronously into a separate RGB slot.
        unsafe {
            capture_adapter::coffee_display_capture_service(
                self.workspace.as_ptr(),
                self.turn.input.awake,
            )
        };
        Some(())
    }
}

impl Buffers {
    pub(super) fn acquire(&mut self) -> Option<u32> {
        mailbox_adapter::coffee_layout_snapshot(&mut self.layout).then_some(self.layout.generation)
    }

    pub(super) fn render(
        &mut self,
        surface: Option<&mut canvas::Canvas<'_>>,
        stale: bool,
    ) -> Option<u64> {
        let layout = &self.layout;
        let commands = layout.commands.get(..usize::from(layout.count))?;
        Some(compose_adapter::render(
            &self.projection,
            &mut self.scratch,
            commands,
            Some(&layout.graph),
            surface,
            stale,
        ))
    }

    pub(super) fn refresh_update(&mut self) -> Option<canvas::update::View> {
        self.observed = crate::ota::display_status(&mut self.status, &mut self.record);
        self.update()?.view()
    }

    pub(super) fn update(&self) -> Option<&UploadStatus> {
        // SAFETY: only a complete status write enables this snapshot. An
        // unavailable authority revokes the previous observation immediately.
        self.observed
            .then(|| unsafe { self.status.assume_init_ref() })
    }
}
