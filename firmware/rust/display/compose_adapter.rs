//! Use the same detached layout for signature calculation and painting.
//! The driver only receives synchronous drawing commands.
use super::{
    canvas::{Canvas, coffee_display_paint, thermal::Readings},
    render::{Action, Pass, coffee_display_next},
    text::Words,
};
use crate::{
    Context,
    snapshots::{
        Cursor, DisplayProjection, DisplayScratch, Graph, MachineSnapshot, UiCommand, UiPayload,
    },
};
use core::mem::MaybeUninit;

struct Job<'a, 'canvas> {
    pass: Pass<'a>,
    cursor: Cursor,
    chart: MaybeUninit<Readings<'a>>,
    machine: &'a MachineSnapshot,
    temperatures: &'a mut [f64; 60],
    heaters: &'a mut [f64; 60],
    words: &'a mut Words,
    surface: Option<&'a mut Canvas<'canvas>>,
    stale: bool,
}

unsafe extern "C" {
    fn coffee_display_primitive(context: Context, command: &UiCommand);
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
        commands: commands.as_ptr(),
        count: commands.len(),
        paint: surface.is_some(),
        firmware: firmware(),
    };
    coffee_display_compose(&mut Job {
        pass,
        cursor: Cursor::EMPTY,
        chart: MaybeUninit::uninit(),
        machine: &state.machine,
        temperatures: &mut scratch.temperatures,
        heaters: &mut scratch.heaters,
        words: &mut scratch.words,
        surface,
        stale,
    })
}

// Keep the composer's independent stack check while calling it directly.
#[inline(never)]
#[unsafe(no_mangle)]
fn coffee_display_compose(job: &mut Job<'_, '_>) -> u64 {
    job.pass.select_page();
    loop {
        // SAFETY: the command prefix belongs to the task until this call
        // returns. Cursor and formatting space are separate from the layout.
        let action = unsafe { coffee_display_next(&job.pass, &mut job.cursor, job.words) };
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
                // SAFETY: the panel consumes the command synchronously.
                unsafe { coffee_display_primitive(canvas.context, &job.cursor.command) };
                if last {
                    return job.cursor.signature;
                }
            }
            (Action::Paint, Some(canvas)) => {
                // SAFETY: page references come from the tagged frame.
                unsafe { coffee_display_paint(canvas, Some(&job.pass), Some(&job.cursor), None) };
            }
            (Action::Chart | Action::ChartWithWindows, Some(canvas)) => {
                Readings::panel(
                    &mut job.chart,
                    &job.pass,
                    job.machine,
                    job.temperatures,
                    job.heaters,
                    matches!(action, Action::ChartWithWindows),
                );
                // SAFETY: the chart borrows the initialized sample prefixes
                // and timestamp array until paint returns, before reuse.
                unsafe {
                    coffee_display_paint(canvas, None, None, Some(job.chart.assume_init_ref()))
                };
            }
        }
    }
}
