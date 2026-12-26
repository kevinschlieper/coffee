//! Use the same detached layout for signature calculation and painting.
//! The driver only receives synchronous drawing commands.
use super::{
    canvas::{Canvas, thermal::Readings},
    canvas_adapter::{Paint, next_command, paint},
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
    compose(&mut Job {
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

#[inline(never)]
#[forbid(unsafe_code)]
fn compose(job: &mut Job<'_, '_>) -> u64 {
    job.pass.select_page();
    loop {
        let action = next_command(&job.pass, job.commands, &mut job.cursor, job.words);
        match (action, job.surface.as_deref_mut()) {
            (Action::Done, None) => return job.cursor.signature,
            (_, None) => return 0,
            (Action::Primitive | Action::Done, Some(canvas)) => {
                let last = matches!(action, Action::Done);
                if last {
                    if !job.stale {
                        return job.cursor.signature;
                    }
                    // Publication can race acquisition. Mark the drawn frame
                    // only, without modifying the retained layout signature.
                    canvas.stale_marker(&mut job.cursor.command);
                }
                canvas.driver.primitive(&job.cursor.command);
                if last {
                    return job.cursor.signature;
                }
            }
            (Action::Paint, Some(canvas)) => paint(canvas, Paint::Command(&job.pass, &job.cursor)),
            (Action::Chart | Action::ChartWithWindows, Some(canvas)) => {
                // Only the first chart needs to decode the detached snapshot.
                // Keep the resulting borrows in the frame, outside the paint stack.
                if let Some((temperatures, heaters)) = job.samples.take() {
                    Readings::panel(
                        &mut job.chart,
                        &job.pass,
                        job.machine,
                        temperatures,
                        heaters,
                    );
                }
                if let Some(data) = job.chart.as_mut() {
                    data.windows =
                        matches!(action, Action::ChartWithWindows).then_some(job.pass.model);
                    paint(canvas, Paint::Chart(data));
                }
            }
        }
    }
}
