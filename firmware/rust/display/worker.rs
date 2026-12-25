//! Single display owner. Only a successfully acquired layout can change
//! the retained signature. A failed mailbox read cannot wake a blank panel.
mod buffers;
mod orientation;
use super::*;
use crate::{Context, startup::worker as checkpoint};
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
    Configure,
    Allocate,
    Clear,
    PushBlank,
    Clock,
    Present,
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
fn abort(service: Driver, turn: &mut Turn, fault: Fault) {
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
    turn.io.operation = Operation::Abort;
    service.invoke(core::ptr::null_mut(), turn);
}

// Only the pending driver command crosses the platform boundary.
#[derive(Default)]
struct Turn {
    input: Input,
    audio: sound::Audio,
    touch: bool,
    io: Exchange,
}

#[derive(Default)]
#[repr(C)]
struct Exchange {
    utc: i64,
    operation: Operation,
    result: bool,
    speaker_value: u8,
    period_ms: u16,
    orientation: orientation::Turn,
    last_frame: u32,
    storage_size: u16,
    resources: buffers::Resources,
}

const _: () = assert!(
    size_of::<Exchange>()
        == if cfg!(target_pointer_width = "32") {
            48
        } else {
            64
        }
        && core::mem::offset_of!(Exchange, operation) == 8
        && core::mem::offset_of!(Exchange, storage_size) == 32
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
    turn: &'a mut Turn,
}

#[forbid(unsafe_code)]
impl<'a> Panel<'a> {
    #[inline(never)]
    fn open(service: Driver, turn: &'a mut Turn) -> Option<Self> {
        use Operation::*;
        turn.audio.volume = settings::sound().0;
        turn.io.orientation.prepare();
        checkpoint(c"display_task_enter", c"display", c"enter", None);
        turn.io.operation = Open;
        service.invoke(core::ptr::null_mut(), turn);
        if !turn.io.orientation.opened() {
            abort(service, turn, Fault::Rotation);
            return None;
        }
        turn.io.storage_size = buffers::SIZE;
        turn.io.operation = Workspace;
        let Some(workspace) = NonNull::new(service.invoke(core::ptr::null_mut(), turn)) else {
            abort(service, turn, Fault::Storage);
            return None;
        };
        let mut panel = Self {
            workspace,
            service,
            turn,
        };
        let has_storage = panel.turn.io.resources.has_storage();
        if has_storage {
            panel.perform(Allocate)?;
        }
        if !has_storage || !panel.turn.io.result {
            // The workspace has a constructed canvas but no sprite. Consume
            // the workspace before reporting failure or deleting the task.
            panel.turn.io.operation = Release;
            service.invoke(workspace.as_ptr(), panel.turn);
            abort(
                service,
                panel.turn,
                if has_storage {
                    Fault::Canvas
                } else {
                    Fault::Storage
                },
            );
            return None;
        }
        checkpoint(c"display_canvas_ready", c"display", c"ok", None);
        panel.perform(Speaker)?;
        panel.turn.audio.ready = panel.turn.io.result;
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
            panel.turn.io.speaker_value = panel.turn.audio.volume;
            panel.perform(Volume)?;
        }
        Some(panel)
    }

    fn sound(&mut self, speaker: &mut sound::Speaker) -> Option<()> {
        use Operation::*;
        if !self.turn.audio.ready {
            return Some(());
        }
        self.turn.audio.playing = if self.turn.audio.active {
            self.perform(Playing)?;
            self.turn.io.result
        } else {
            false
        };
        let plan = speaker.plan(&mut self.turn.audio);
        if plan.adjust {
            self.turn.io.speaker_value = self.turn.audio.volume;
            self.perform(Volume)?;
        }
        if plan.stop {
            self.perform(StopSpeaker)?;
            self.turn.audio.active = false;
        }
        if plan.cue != sound::Cue::None {
            if !self.turn.audio.active {
                self.perform(StartSpeaker)?;
                if !self.turn.io.result {
                    // A failed begin can leave the amp or I2S partially configured.
                    return self.perform(StopSpeaker);
                }
                self.turn.audio.active = true;
            }
            self.turn.io.speaker_value = plan.cue as u8;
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
        self.turn.io.operation = operation;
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
            if !allows_sleep(&mut self.schedule, &sleep, panel.turn.io.utc) {
                plan.reason = Reason::KeptAwake;
            }
        }
        locked(|state| presentation::plan(&mut state.counters, plan.reason, plan.manual));
        Some(plan)
    }

    fn cycle(&mut self, panel: &mut Panel<'_>, buffers: &mut buffers::Buffers) -> Option<()> {
        use Operation::*;
        panel.turn.io.period_ms = 200;
        panel.perform(Delay)?;
        let started = clock();
        locked(|state| state.begin(started));
        panel.refresh(&mut buffers.projection)?;
        if panel.turn.audio.ready {
            sound::observe(
                &buffers.projection.input,
                buffers.projection.frame.view,
                &mut panel.turn.audio,
            );
            panel.sound(&mut self.speaker)?;
        }
        if panel.orient()? {
            coffee_display_applied(&mut self.display, ROTATED, 0, false);
            return Some(());
        }
        presentation_adapter::inputs(&mut panel.turn.input);
        let overlay = buffers.refresh_update();
        if !panel.turn.touch {
            panel.perform(Button)?;
            panel.turn.input.button = panel.turn.io.result;
        }
        panel.turn.input.button |= super::handoff::take_button();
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
            return panel.capture();
        }

        if plan.draw == Draw::IfChanged && buffers.projection.unchanged() {
            locked(|state| state.counters.skip(false));
            return panel.capture();
        }
        let presented;
        if plan.draw == Draw::Overlay {
            let installing = buffers.update()?.paint(panel.surface()?, overlay?);
            presented = Some(panel.present()?);
            coffee_display_applied(&mut self.display, OVERLAY, 0, false);
            if installing {
                buffers.update()?.presented();
            }
        } else {
            let Some(generation) = buffers.acquire() else {
                return panel.capture();
            };
            let signature = buffers.render(None, panel.turn.input.stale)?;
            let unchanged = plan.draw != Draw::Redraw && self.signature == signature;
            if !unchanged {
                panel.turn.input.stale =
                    locked(|state| coffee_display_ui_stale(state.ui.available));
                let stale = panel.turn.input.stale;
                buffers.render(Some(panel.surface()?), stale)?;
            }
            buffers.projection.remember();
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
        panel.capture()
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_display_task(
    #[cfg(target_arch = "xtensa")] _argument: Context,
    #[cfg(not(target_arch = "xtensa"))] driver: &Driver,
) {
    #[cfg(target_arch = "xtensa")]
    let driver = &Driver {};
    let mut turn = Turn::default();
    if let Some(mut panel) = Panel::open(*driver, &mut turn) {
        panel.run();
    }
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_rotation(workspace: NonNull<core::ffi::c_void>, driver: &Driver) -> bool {
    Panel {
        workspace,
        service: *driver,
        turn: &mut Turn::default(),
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
    turn: core::mem::MaybeUninit<Turn>,
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_audio(
    state: &mut HostAudio,
    workspace: NonNull<core::ffi::c_void>,
    driver: &Driver,
    volume: u8,
    snapshot: &crate::snapshots::Snapshot,
    view: u8,
) -> bool {
    const _: () = assert!(size_of::<HostAudio>() <= 208 && align_of::<HostAudio>() <= 8);
    if state.initialized == 0 {
        state.speaker.write(sound::Speaker::default());
        let turn = state.turn.write(Turn::default());
        state.initialized = 1;
        turn.audio.ready = true;
        turn.audio.volume = volume;
    }
    // SAFETY: the initialized marker is set only after both writes.
    let turn = unsafe { state.turn.assume_init_mut() };
    sound::observe(snapshot, view, &mut turn.audio);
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
