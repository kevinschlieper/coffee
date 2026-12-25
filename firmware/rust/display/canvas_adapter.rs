//! A panel borrows the task's private M5 surface. Preview calls borrow
//! VM-decoded native arrays only until the batch has been copied.
use super::{
    canvas::{Canvas, Mark, thermal::Readings},
    render::{Action, Pass},
    text::Words,
};
#[cfg(not(target_arch = "xtensa"))]
use crate::snapshots::UploadStatus;
use crate::{
    Context,
    snapshots::{Cursor, Model},
};

#[repr(C)]
pub(super) struct Driver {
    context: Context,
    #[cfg(not(target_arch = "xtensa"))]
    emit: Option<extern "C" fn(Context, &Mark, *const u8) -> i32>,
}

#[cfg(target_arch = "xtensa")]
unsafe extern "C" {
    fn coffee_canvas_draw(context: Context, mark: &Mark, caption: *const u8) -> i32;
}

impl Driver {
    pub(super) fn draw(&mut self, mark: &Mark, caption: Option<&[u8; 80]>) -> i32 {
        let caption = caption.map_or(core::ptr::null(), |line| line.as_ptr());
        #[cfg(not(target_arch = "xtensa"))]
        return self
            .emit
            .map_or(0, |emit| emit(self.context, mark, caption));
        #[cfg(target_arch = "xtensa")]
        // SAFETY: the display owns the canvas for this call. M5 consumes
        // the mark and optional caption synchronously.
        unsafe {
            coffee_canvas_draw(self.context, mark, caption)
        }
    }

    #[cfg(any(target_arch = "xtensa", feature = "screen-host"))]
    pub(super) fn primitive(&mut self, command: &crate::snapshots::UiCommand) {
        unsafe extern "C" {
            fn coffee_display_primitive(context: Context, command: &crate::snapshots::UiCommand);
        }
        // SAFETY: the owner exclusively borrows its original surface. The
        // driver consumes the command before the cursor advances.
        unsafe { coffee_display_primitive(self.context, command) }
    }
}

#[repr(C)]
pub(super) struct Input<'a> {
    target: f64,
    now: u64,
    temperatures: *const f64,
    heaters: *const f64,
    timestamps: *const u64,
    windows: Option<&'a Model>,
    temperature_count: u16,
    heater_count: u16,
    temperature_axis: bool,
    heat_axis: bool,
}

impl Input<'_> {
    unsafe fn borrow(&self) -> Readings<'_> {
        unsafe fn prefix<'a, T>(p: *const T, count: usize) -> &'a [T] {
            if p.is_null() {
                return &[];
            }
            // SAFETY: each C array supplies its declared prefix for the
            // entire call. Empty streams may also be null.
            unsafe { core::slice::from_raw_parts(p, count) }
        }
        let n = usize::from(self.temperature_count.min(60));
        let m = usize::from(self.heater_count.min(60));
        let count = n.max(m);
        Readings {
            target: self.target,
            now: self.now,
            temperatures: unsafe { prefix(self.temperatures, n) },
            heaters: unsafe { prefix(self.heaters, m) },
            timestamps: unsafe { prefix(self.timestamps, count) },
            windows: self.windows,
            count,
            temperature_axis: self.temperature_axis,
            heat_axis: self.heat_axis,
        }
    }
}

// Keep the interpreter's independently checked entry. A borrow of the
// admitted layout lasts for one step and never survives task handoff.
#[inline(never)]
#[unsafe(no_mangle)]
pub(super) fn coffee_display_next(
    pass: &Pass<'_>,
    commands: &[crate::snapshots::UiCommand],
    cursor: &mut Cursor,
    words: &mut Words,
) -> Action {
    pass.next(commands, cursor, words)
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_display_command(
    pass: &Pass<'_>,
    command: &crate::snapshots::UiCommand,
    cursor: &mut Cursor,
    words: &mut Words,
) -> Action {
    coffee_display_next(pass, core::slice::from_ref(command), cursor, words)
}

pub(super) enum Paint<'a> {
    Command(&'a Pass<'a>, &'a Cursor),
    Chart(&'a Readings<'a>),
}

// The panel and the VM preview both enter this independently bounded
// renderer with typed inputs. Only the preview accepts foreign arrays.
#[inline(never)]
#[unsafe(no_mangle)]
pub(super) fn coffee_display_paint(canvas: &mut Canvas<'_>, item: Paint<'_>) {
    if !canvas.begin() {
        return;
    }
    match item {
        Paint::Command(pass, cursor) => canvas.paint(pass, cursor),
        Paint::Chart(data) => canvas.rolling(data),
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_display_preview(canvas: &mut Canvas<'_>, data: &Input<'_>) {
    // SAFETY: VM and host preview buffers live through this synchronous batch.
    let readings = unsafe { data.borrow() };
    coffee_display_paint(canvas, Paint::Chart(&readings));
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_display_paint(canvas: &mut Canvas<'_>, pass: &Pass<'_>, cursor: &Cursor) {
    coffee_display_paint(canvas, Paint::Command(pass, cursor));
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
extern "C" fn coffee_test_overlay(canvas: &mut Canvas<'_>, status: &UploadStatus) {
    if let Some(view) = status.view() {
        canvas.overlay(status, view);
    }
}
