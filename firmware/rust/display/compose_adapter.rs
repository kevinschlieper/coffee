//! Use the same detached layout for signature calculation and painting.
//! The driver only receives synchronous drawing commands.
use super::{
    canvas::{Canvas, thermal::Readings},
    canvas_adapter::{Paint, coffee_display_next, coffee_display_paint},
    render::{Action, Pass},
    text::Words,
};
use crate::snapshots::{
    Cursor, DisplayProjection, DisplayScratch, Graph, MachineSnapshot, UiCommand, UiPayload,
};

struct Job<'a, 'canvas> {
    pass: Pass<'a>,
    commands: &'a [UiCommand],
    cursor: Cursor,
    machine: &'a MachineSnapshot,
    samples: Option<(&'a mut [f64; 60], &'a mut [f64; 60])>,
    chart: Option<Readings<'a>>,
    words: &'a mut Words,
    surface: Option<&'a mut Canvas<'canvas>>,
    stale: bool,
}

unsafe extern "C" {
    static coffee_firmware_version: core::ffi::c_char;
}

// The generated firmware identifier is a NUL-terminated string. Host
// drivers supply a shorter test identifier under the same contract.
fn firmware() -> UiPayload {
    let mut bytes = UiPayload::default();
    let src = (&raw const coffee_firmware_version).cast::<u8>();
    let capacity = bytes.len().saturating_sub(1);
    for (i, dst) in bytes.iter_mut().take(capacity).enumerate() {
        // SAFETY: stop at the first NUL and leave room for the terminator.
        let b = unsafe { *src.add(i) };
        if b == 0 {
            break;
        }
        *dst = b;
    }
    bytes
}

#[cfg(not(target_arch = "xtensa"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn coffee_test_render(
    state: &DisplayProjection,
    scratch: &mut DisplayScratch,
    commands: *const UiCommand,
    count: usize,
    graph: Option<&Graph>,
    canvas: Option<&mut Canvas<'_>>,
) -> u64 {
    if commands.is_null() || count > super::admit::op::MAX_COMMANDS {
        return 0;
    }
    let commands = unsafe { core::slice::from_raw_parts(commands, count) };
    render(state, scratch, commands, graph, canvas, false)
}

#[inline(never)]
pub(super) fn render(
    state: &DisplayProjection,
    scratch: &mut DisplayScratch,
    commands: &[UiCommand],
    graph: Option<&Graph>,
    surface: Option<&mut Canvas<'_>>,
    stale: bool,
) -> u64 {
    let pass = Pass {
        head_us: state.machine.graph_head_us,
        frame: &state.frame,
        model: &state.model,
        graph,
        plan: None,
        statistics: None,
        goal: None,
        paint: surface.is_some(),
        firmware: firmware(),
    };
    coffee_display_compose(&mut Job {
        pass,
        commands,
        cursor: Cursor::EMPTY,
        machine: &state.machine,
        samples: Some((&mut scratch.temperatures, &mut scratch.heaters)),
        chart: None,
        words: &mut scratch.words,
        surface,
        stale,
    })
}

// Keep the composer's independent stack check while calling it directly.
#[inline(never)]
#[unsafe(no_mangle)]
fn coffee_display_compose(job: &mut Job<'_, '_>) -> u64 {
    job.compose()
}

#[forbid(unsafe_code)]
impl Job<'_, '_> {
    fn compose(&mut self) -> u64 {
        self.pass.select_page();
        loop {
            let action =
                coffee_display_next(&self.pass, self.commands, &mut self.cursor, self.words);
            match (action, self.surface.as_deref_mut()) {
                (Action::Done, None) => return self.cursor.signature,
                (_, None) => return 0,
                (Action::Primitive | Action::Done, Some(canvas)) => {
                    let last = matches!(action, Action::Done);
                    if last {
                        if !self.stale {
                            return self.cursor.signature;
                        }
                        // Publication can race acquisition. Mark the drawn frame
                        // only, without modifying the retained layout signature.
                        canvas.stale_marker(&mut self.cursor.command);
                    }
                    canvas.driver.primitive(&self.cursor.command);
                    if last {
                        return self.cursor.signature;
                    }
                }
                (Action::Paint, Some(canvas)) => {
                    coffee_display_paint(canvas, Paint::Command(&self.pass, &self.cursor))
                }
                (Action::Chart | Action::ChartWithWindows, Some(canvas)) => {
                    // Only the first chart needs to decode the detached snapshot.
                    // Keep the resulting borrows in the frame, outside the paint stack.
                    if let Some((temperatures, heaters)) = self.samples.take() {
                        Readings::panel(
                            &mut self.chart,
                            &self.pass,
                            self.machine,
                            temperatures,
                            heaters,
                        );
                    }
                    if let Some(data) = self.chart.as_mut() {
                        data.windows =
                            matches!(action, Action::ChartWithWindows).then_some(self.pass.model);
                        coffee_display_paint(canvas, Paint::Chart(data));
                    }
                }
            }
        }
    }
}
