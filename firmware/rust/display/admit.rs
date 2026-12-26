//! Layout admission is independent of panel drawing. The parser owns the
//! scratch commands exclusively until the entire layout has been admitted.
#![forbid(unsafe_code)]
use super::{field, text::Template};
use crate::snapshots::{Frame, Graph, UiCommand};
pub(super) mod op {
    include!(concat!(env!("OUT_DIR"), "/display_ops.rs"));
}
use op::*;

const _: () =
    assert!(size_of::<UiCommand>() == 46 && core::mem::offset_of!(UiCommand, payload) == 22);

// Binding zero denotes a literal. Compare the entire VM string, including
// any embedded NUL, before admitting a field or font.
pub(super) fn binding(name: &[u8]) -> u8 {
    field::NAMES
        .iter()
        .position(|&id| id == name)
        .map_or(0, |i| (i + 1) as u8)
}

pub(super) fn font(name: &[u8]) -> Option<u8> {
    const FONTS: [&[u8]; FONT_COUNT as usize] = [
        b"Font0",
        b"DejaVu9",
        b"DejaVu12",
        b"DejaVu18",
        b"DejaVu40",
        b"DejaVu24",
        b"DejaVu56",
    ];
    FONTS.iter().position(|&id| id == name).map(|i| i as u8)
}

pub(super) fn text(value: &[u8], capacity: usize) -> bool {
    value.len() < capacity && value.iter().all(|&b| b >= 0x20)
}

pub(super) struct TaskPlot {
    pub span: u32,
    pub observed: u32,
    pub bloom: Option<(u32, u32)>,
    pub pump: Option<u32>,
}

impl UiCommand {
    /// The original workspace graph omitted pressure. Preserve that
    /// form without letting it enable a trace it did not provide.
    pub(super) fn set_task_graph(
        &mut self,
        graph: &mut Graph,
        legacy: bool,
        &[
            mask,
            target,
            span,
            observed,
            start,
            end,
            bloom,
            marker,
            pump,
        ]: &[i32; 9],
    ) -> bool {
        if !(0..=if legacy { 15 } else { 31 }).contains(&mask)
            || !(i32::from(i16::MIN)..=1500).contains(&target)
            || ![span, observed, start, end, marker]
                .into_iter()
                .all(|v| (0..=0x3fff_ffff).contains(&v))
            || !matches!(bloom, 0 | 1)
            || !matches!(pump, 0 | 1)
            || (bloom == 1 && end <= start)
        {
            return false;
        }
        if legacy {
            graph.pressure_trace.fill(super::graph::EMPTY);
        }
        self.opcode = TASK_GRAPH;
        self.args = [
            mask as i16,
            target as i16,
            span as i16,
            (span >> 16) as i16,
            observed as i16,
            (observed >> 16) as i16,
        ];
        // A fixed-size packet keeps the length invariant in the type.
        // The two flags were admitted as 0 or 1 above. Reserve the tail.
        let [s0, s1, s2, s3] = start.to_le_bytes();
        let [e0, e1, e2, e3] = end.to_le_bytes();
        let [m0, m1, m2, m3] = marker.to_le_bytes();
        self.payload = [
            s0,
            s1,
            s2,
            s3,
            e0,
            e1,
            e2,
            e3,
            bloom as u8,
            0,
            m0,
            m1,
            m2,
            m3,
            pump as u8,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ];
        true
    }

    pub(super) fn task_plot(&self) -> TaskPlot {
        let p = &self.payload;
        let pair = |lo: i16, hi: i16| u32::from(lo as u16) | (u32::from(hi as u16) << 16);
        let start = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
        let end = u32::from_le_bytes([p[4], p[5], p[6], p[7]]);
        let marker = u32::from_le_bytes([p[10], p[11], p[12], p[13]]);
        TaskPlot {
            span: pair(self.args[2], self.args[3]),
            observed: pair(self.args[4], self.args[5]),
            bloom: (p[8] != 0 || p[9] != 0).then_some((start, end)),
            pump: (p[14] != 0 || p[15] != 0).then_some(marker),
        }
    }

    fn graph_valid(&self) -> bool {
        let plot = self.task_plot();
        let bloom = i16::from_le_bytes([self.payload[8], self.payload[9]]);
        (0..=31).contains(&self.args[0])
            && (self.args[1] == i16::MIN || (0..=1500).contains(&self.args[1]))
            && (bloom == 0 || (bloom == 1 && plot.bloom.is_some_and(|(start, end)| end > start)))
            && plot.span >= 100
    }

    fn template_valid(&self) -> bool {
        self.binding == 0
            || Template::read(
                &self.payload,
                usize::from(self.binding) >= field::RECIPE_NAME,
            )
            .is_some()
    }

    fn text_valid(&self) -> bool {
        self.payload
            .iter()
            .position(|&c| c == 0)
            .and_then(|end| self.payload.get(..end))
            .is_some_and(|s| text(s, self.payload.len()))
    }

    fn valid(&self, width: u16, height: u16) -> bool {
        let point = |x: i16, y: i16| x >= 0 && (x as u16) < width && y >= 0 && (y as u16) < height;
        let radius = |r| (0..=32).contains(&r);
        let [a, b, c, d, e, f] = self.args;
        if usize::from(self.binding) >= Frame::EMPTY.value.len() {
            return false;
        }
        match self.opcode {
            WHEN => self.binding != 0 && a >= 0 && (a as usize) < MAX_COMMANDS,
            END_WHEN | READY_GRAPH | LIVE_GRAPH | TEMPERATURE_GRAPH | PLAN | STATISTICS
            | FILL_SCREEN | TEXT_COLOR => true,
            TEXT_WRAP => matches!(a, 0 | 1),
            FONT => self.font < FONT_COUNT,
            TEXT_SIZE => (250..=4000).contains(&a),
            TEXT | TEXT_RIGHT => self.text_valid() && self.template_valid() && point(a, b),
            LINE => point(a, b) && point(c, d),
            CIRCLE | FILL_CIRCLE => point(a, b) && radius(c),
            ARC => {
                point(a, b)
                    && radius(c)
                    && radius(d)
                    && (0..=360).contains(&e)
                    && (0..=360).contains(&f)
            }
            TASK_GRAPH => self.graph_valid(),
            _ => false,
        }
    }
}

// Encode the pending parent in the WHEN's unused jump slot. END_WHEN
// replaces it with a strictly forward target. A failed parse is discarded.
pub(super) fn link(commands: &mut [UiCommand]) -> i32 {
    let mut parent = -1_i16;
    let mut graph = false;
    for i in 0..commands.len() {
        match commands[i].opcode {
            WHEN => {
                commands[i].args[0] = parent;
                parent = i as i16;
            }
            END_WHEN => {
                let Some(start) = commands.get_mut(parent as usize) else {
                    return -1;
                };
                parent = core::mem::replace(&mut start.args[0], i as i16);
            }
            TASK_GRAPH => graph = true,
            TEXT | TEXT_RIGHT if !commands[i].template_valid() => return -1,
            _ => (),
        }
    }
    if parent == -1 { i32::from(graph) } else { -1 }
}

pub(super) fn valid(commands: &[UiCommand], width: u16, height: u16, graph: bool) -> bool {
    if commands.first().map(|c| c.opcode) != Some(FILL_SCREEN) {
        return false;
    }
    let mut seen = false;
    for (i, c) in commands.iter().enumerate() {
        if !c.valid(width, height) {
            return false;
        }
        if c.opcode == WHEN {
            let end = c.args[0] as usize;
            if end <= i || commands.get(end).map(|c| c.opcode) != Some(END_WHEN) {
                return false;
            }
        }
        if c.opcode == TASK_GRAPH && core::mem::replace(&mut seen, true) {
            return false;
        }
    }
    seen == graph
}
