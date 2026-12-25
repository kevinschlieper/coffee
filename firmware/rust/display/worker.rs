//! Single display owner. Only a successfully acquired layout can change
//! the retained signature. A failed mailbox read cannot wake a blank panel.
mod buffers;
mod orientation;
use super::*;
use crate::{Context, startup_adapter::worker as checkpoint};
use calendar::{Schedule, allows_sleep};
use core::ptr::NonNull;
use presentation_adapter::{clock, locked};

#[repr(u8)]
#[derive(Default)]
enum Operation {
    #[default]
    Open,
    Delay,
    Playing,
    Volume,
    StopSpeaker,
    StartSpeaker,
    Play,
    LockUi,
    Configure,
    Allocate,
    Restore,
    Clear,
    UnlockUi,
    PushBlank,
    Inputs,
    Clock,
    Present,
    Capture,
    Sleep,
    Wake,
    Rebase,
    Button,
    Workspace,
    Release,
    Speaker,
    Abort,
}

enum Fault {
    Rotation,
    Storage,
    Canvas,
}

#[forbid(unsafe_code)]
#[inline(never)]
fn abort(service: Driver, turn: &mut Exchange, fault: Fault) {
    let (stage, detail, count_error) = match fault {
        Fault::Rotation => (
            c"display_rotation_init_failed",
            c"rotation dimensions did not match CoreS3 panel",
            false,
        ),
        Fault::Storage => (
            c"display_model_create_failed",
            c"display state allocation failed",
            false,
        ),
        Fault::Canvas => (
            c"display_canvas_create_failed",
            c"display sprite allocation failed",
            true,
        ),
    };
    if count_error {
        locked(|state| state.counters.canvas_error());
    }
    checkpoint(stage, c"display", c"degraded", Some(detail));
    turn.operation = Operation::Abort;
    service.invoke(core::ptr::null_mut(), turn);
}

#[derive(Default)]
#[repr(C)]
struct Exchange {
    input: Input,
    utc: i64,
    operation: Operation,
    result: bool,
    speaker_value: u8,
    period_ms: u16,
    audio: sound::Audio,
    orientation: orientation::Turn,
    update: *mut canvas::update::Update<'static>,
    update_record: *mut crate::ota::DisplayRecord,
    projection: *mut crate::snapshots::DisplayProjection,
    layout: *mut crate::snapshots::DisplayLayout,
    scratch: *mut crate::snapshots::DisplayScratch,
    network: Context,
    surface: *mut canvas::Canvas<'static>,
}

const _: () = assert!(
    size_of::<Exchange>()
        == if cfg!(target_pointer_width = "32") {
            152
        } else {
            176
        }
        && core::mem::offset_of!(Exchange, orientation) == 104
        && core::mem::offset_of!(Exchange, operation) == 48
);

// Only host witnesses supply a substitute panel. On the board this
// zero-sized port is bound directly to the M5 service.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Driver {
    #[cfg(not(target_arch = "xtensa"))]
    service: extern "C" fn(Context, &mut Exchange) -> Context,
}

struct Panel<'a> {
    workspace: NonNull<core::ffi::c_void>,
    service: Driver,
    turn: &'a mut Exchange,
}

#[forbid(unsafe_code)]
impl<'a> Panel<'a> {
    #[inline(never)]
    fn open(service: Driver, turn: &'a mut Exchange) -> Option<Self> {
        use Operation::*;
        turn.audio.volume = settings::sound().0;
        turn.orientation.prepare();
        checkpoint(c"display_task_enter", c"display", c"enter", None);
        turn.operation = Open;
        service.invoke(core::ptr::null_mut(), turn);
        if !turn.orientation.opened() {
            abort(service, turn, Fault::Rotation);
            return None;
        }
        turn.operation = Workspace;
        let Some(workspace) = NonNull::new(service.invoke(core::ptr::null_mut(), turn)) else {
            abort(service, turn, Fault::Storage);
            return None;
        };
        let mut panel = Self {
            workspace,
            service,
            turn,
        };
        panel.perform(Allocate)?;
        if !panel.turn.result {
            // The workspace has a constructed canvas but no sprite. Consume
            // the workspace before reporting failure or deleting the task.
            panel.turn.operation = Release;
            service.invoke(workspace.as_ptr(), panel.turn);
            abort(service, panel.turn, Fault::Canvas);
            return None;
        }
        checkpoint(c"display_canvas_ready", c"display", c"ok", None);
        panel.perform(Speaker)?;
        panel.turn.audio.ready = panel.turn.result;
        let (status, detail) = if panel.turn.audio.ready {
            (c"ok", c"speaker initialization deferred until first cue")
        } else {
            (c"degraded", c"speaker unavailable")
        };
        checkpoint(c"shot_sound_ready", c"display", status, Some(detail));
        handoff::presented(true);
        capture_adapter::activate();
        panel.turn.input.awake = true;
        panel.perform(Rebase)?;
        if panel.turn.audio.ready {
            panel.turn.speaker_value = panel.turn.audio.volume;
            panel.perform(Volume)?;
        }
        Some(panel)
    }

    fn sound(&mut self, speaker: &mut sound::Speaker) -> Option<()> {
        use Operation::*;
        if !self.turn.audio.ready {
            return Some(());
        }
        self.sample_sound()?;
        self.turn.audio.playing = if self.turn.audio.active {
            self.perform(Playing)?;
            self.turn.result
        } else {
            false
        };
        let plan = speaker.plan(&mut self.turn.audio);
        if plan.adjust {
            self.turn.speaker_value = self.turn.audio.volume;
            self.perform(Volume)?;
        }
        if plan.stop {
            self.perform(StopSpeaker)?;
            self.turn.audio.active = false;
        }
        if plan.cue != sound::Cue::None {
            if !self.turn.audio.active {
                self.perform(StartSpeaker)?;
                if !self.turn.result {
                    // A failed begin can leave the amp or I2S partially configured.
                    return self.perform(StopSpeaker);
                }
                self.turn.audio.active = true;
            }
            self.turn.speaker_value = plan.cue as u8;
            self.perform(Play)?;
        }
        Some(())
    }

    // A failed acquisition must leave the panel asleep. Only a fully
    // composed layout or overlay reaches this point.
    fn present(&mut self) -> Option<(u64, u64)> {
        let rendered = clock();
        if !self.turn.input.awake {
            self.perform(Operation::Wake)?;
            handoff::presented(true);
            locked(|state| presentation::wake(&mut state.counters, clock()));
            self.turn.input.awake = true;
        }
        self.perform(Operation::Present)?;
        Some((rendered, clock()))
    }

    fn perform(&mut self, operation: Operation) -> Option<()> {
        self.turn.operation = operation;
        let ptr = self.workspace.as_ptr();
        (self.service.invoke(ptr, self.turn) == ptr).then_some(())
    }
}

#[derive(Default)]
struct Owner {
    display: Display,
    schedule: Schedule,
    speaker: sound::Speaker,
    signature: u64,
}

#[forbid(unsafe_code)]
impl Owner {
    // Calendar conversion and power accounting finish before painting.
    // Keep their scratch out of the frame retained across the OTA read.
    #[inline(never)]
    fn power(&mut self, panel: &mut Panel<'_>) -> Option<Plan> {
        let mut plan = coffee_display_plan(&mut self.display, &panel.turn.input);
        if plan.reason == Reason::Idle {
            let sleep = settings::sleep();
            if sleep.enabled && sleep.scheduled {
                panel.perform(Operation::Clock)?;
            }
            if !allows_sleep(&mut self.schedule, &sleep, panel.turn.utc) {
                plan.reason = Reason::KeptAwake;
            }
        }
        locked(|state| presentation::plan(&mut state.counters, plan.reason, plan.manual));
        Some(plan)
    }

    fn cycle(&mut self, panel: &mut Panel<'_>) -> Option<()> {
        use Operation::*;
        panel.turn.period_ms = 200;
        panel.perform(Delay)?;
        let started = clock();
        locked(|state| state.begin(started));
        panel.refresh()?;
        panel.sound(&mut self.speaker)?;
        if panel.orient()? {
            coffee_display_applied(&mut self.display, ROTATED, 0, false);
            return Some(());
        }
        presentation_adapter::inputs(&mut panel.turn.input);
        panel.perform(Inputs)?;
        panel.refresh_update();
        if !panel.turn.orientation.touch {
            panel.perform(Button)?;
        }
        panel.turn.input.button |= super::handoff::take_button();
        let overlay = panel.update().and_then(|u| u.view());
        panel.turn.input.overlay = overlay.is_some();
        let plan = self.power(panel)?;
        if plan.reason == Reason::Idle {
            if panel.turn.input.awake {
                panel.perform(Sleep)?;
                handoff::presented(false);
                locked(|state| {
                    presentation::sleep(&mut state.counters, &panel.turn.input, clock())
                });
                panel.turn.input.awake = false;
            }
            locked(|state| state.counters.skip(true));
            return panel.perform(Capture);
        }

        if plan.draw == Draw::IfChanged && panel.projection()?.unchanged() {
            locked(|state| state.counters.skip(false));
            return panel.perform(Capture);
        }
        let presented;
        if plan.draw == Draw::Overlay {
            let installing = panel.update()?.paint(overlay?);
            presented = Some(panel.present()?);
            coffee_display_applied(&mut self.display, OVERLAY, 0, false);
            if installing {
                panel.update()?.presented();
            }
        } else {
            let Some(generation) = panel.acquire() else {
                return panel.perform(Capture);
            };
            let signature = panel.render(false)?;
            let unchanged = plan.draw != Draw::Redraw && self.signature == signature;
            if !unchanged {
                panel.turn.input.stale =
                    locked(|state| coffee_display_ui_stale(state.ui.available));
                panel.render(true)?;
            }
            panel.projection()?.remember();
            presented = if unchanged {
                locked(|state| state.counters.skip(false));
                None
            } else {
                Some(panel.present()?)
            };
            self.signature = signature;
            coffee_display_applied(
                &mut self.display,
                LAYOUT,
                generation,
                panel.turn.input.stale,
            );
        }
        if let Some((rendered, finished)) = presented {
            if locked(|state| state.finish(rendered, finished)) {
                panel.perform(Rebase)?;
            }
            capture_adapter::present(finished);
        }
        panel.perform(Capture)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_display_task(
    #[cfg(target_arch = "xtensa")] _argument: Context,
    #[cfg(not(target_arch = "xtensa"))] driver: &Driver,
) {
    #[cfg(target_arch = "xtensa")]
    let driver = &Driver {};
    let mut turn = Exchange::default();
    if let Some(mut panel) = Panel::open(*driver, &mut turn) {
        let mut owner = Owner::default();
        while owner.cycle(&mut panel).is_some() {}
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_rotation(workspace: NonNull<core::ffi::c_void>, driver: &Driver) -> bool {
    Panel {
        workspace,
        service: *driver,
        turn: &mut Exchange::default(),
    }
    .orient()
        == Some(true)
}

// Exercise the same driver calls across a sequence of detached observations.
#[cfg(not(target_arch = "xtensa"))]
#[repr(C)]
struct HostAudio {
    initialized: u64,
    speaker: core::mem::MaybeUninit<sound::Speaker>,
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_audio(
    state: &mut HostAudio,
    workspace: NonNull<core::ffi::c_void>,
    driver: &Driver,
    turn: &mut Exchange,
    volume: u8,
) -> bool {
    const _: () = assert!(size_of::<HostAudio>() <= 40 && align_of::<HostAudio>() <= 8);
    if state.initialized == 0 {
        state.speaker.write(sound::Speaker::default());
        state.initialized = 1;
        turn.audio.ready = true;
        turn.audio.volume = volume;
    }
    let mut panel = Panel {
        workspace,
        service: *driver,
        turn,
    };
    // SAFETY: the harness retains this initialized, exclusive slot between calls.
    panel
        .sound(unsafe { state.speaker.assume_init_mut() })
        .is_some()
        && panel.turn.audio.active
}
