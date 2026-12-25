//! Validate queue admission once. Selection and editing stay available
//! while a shot is live. Only the storage task borrows a profile or the DB.
#![forbid(unsafe_code)]
use super::{
    recipes::{DRAFT, MAX_TEXT, STAGES},
    request_adapter::{Request, queue::Pending},
};
use crate::{brew::profile::Program, snapshots::RecipeFields};
include!(concat!(env!("OUT_DIR"), "/query_codes.rs"));

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Category {
    Recipe,
    Shot,
    Stop,
    Temperature,
}

// Keep the queue scan in the freestanding owner. Pulling the standard
// library's out-of-line memchr into the static archive requires unwinding.
fn terminated(bytes: &[u8]) -> bool {
    for &byte in bytes {
        if byte == 0 {
            return true;
        }
    }
    false
}

impl Request {
    fn admission(&self) -> Option<Category> {
        use Category::*;
        let has_id = self.id[0] != 0;
        let page = |max| self.offset <= 100_000 && (1..=max).contains(&self.limit);
        match self.kind() {
            RECIPE_CREATE | RECIPE_REVISE => Some(Recipe),
            RECIPE_SELECT | RECIPE_DETAIL | RECIPE_ARCHIVE => has_id.then_some(Recipe),
            RECIPE_PAGE => page(RECIPE_PAGE_MAX).then_some(Recipe),
            SHOT_PAGE => page(SHOT_PAGE_MAX).then_some(Shot),
            SHOT_STATISTICS_PAGE => {
                let q = self.statistics()?;
                let valid = q.from_utc_us >= 0
                    && q.to_utc_us > q.from_utc_us
                    && (1..=SHOT_STATISTICS_PAGE_MAX).contains(&self.limit)
                    && q.snapshot_rowid >= 0
                    && (q.has_snapshot != 0 || q.snapshot_rowid == 0)
                    && (q.has_cursor != 0) == has_id
                    && (!has_id
                        || (q.has_snapshot != 0
                            && (q.from_utc_us..q.to_utc_us).contains(&q.cursor_start_utc_us)));
                valid.then_some(Shot)
            }
            SHOT_DETAIL | REVIEW_GET | REVIEW_SAVE => has_id.then_some(Shot),
            SHOT_SAMPLES => (has_id && page(SHOT_SAMPLE_PAGE_MAX)).then_some(Shot),
            SHOT_SCALE_EVENTS => (has_id && page(SHOT_SCALE_EVENT_PAGE_MAX)).then_some(Shot),
            SHOT_PRESSURE_EVENTS => (has_id && page(SHOT_PRESSURE_EVENT_PAGE_MAX)).then_some(Shot),
            FLOW_DEBUG_PAGE => (has_id && page(4)).then_some(Shot),
            RECORDING_SAMPLES | RECORDING_SCALE_EVENTS | RECORDING_PRESSURE_EVENTS => {
                let max = match self.recording_columns {
                    0 => SHOT_RECORDING_PAGE_MAX,
                    1 | 2 => SHOT_RECORDING_COLUMNS_PAGE_MAX,
                    _ => return None,
                };
                (has_id && page(max)).then_some(Shot)
            }
            STOP_LEARNING_UPDATE => {
                let u = self.update()?;
                (u.profile_key[0] != 0
                    && terminated(&u.profile_key)
                    && u.shot_id[0] != 0
                    && terminated(&u.shot_id)
                    && u.target_cg > 0
                    && u.final_yield_cg >= 0)
                    .then_some(Stop)
            }
            STOP_LEARNING_RESET => terminated(self.stop_key()?).then_some(Stop),
            TEMPERATURE_LEARNING_RESET => {
                terminated(self.temperature_key()?).then_some(Temperature)
            }
            _ => None,
        }
    }
}

#[repr(u32)]
pub(super) enum ProfileResult {
    Queued = 0,
    Length,
    Document,
    Program,
    Memory,
    Unavailable,
}

// Profile authoring is independent of the current selection and running
// shot. This is the only producer of a queue message with owned text.
pub(super) fn profile(
    fields: &RecipeFields,
    kind: u32,
    program: &[u8],
    source: &[u8],
) -> Result<u32, ProfileResult> {
    let stages = kind == u32::from(STAGES);
    if !(stages && program.len() == size_of::<Program>()
        || kind == u32::from(DRAFT) && program.is_empty())
    {
        return Err(ProfileResult::Length);
    }
    if source.len() > MAX_TEXT || source.first() != Some(&b'{') || source.last() != Some(&b'}') {
        return Err(ProfileResult::Document);
    }
    let op = if fields.expected_revision == 0 {
        RECIPE_CREATE
    } else {
        RECIPE_REVISE
    };
    // Preserve the binding's PSRAM preference and internal memory fallback.
    // Copy unaligned VM bytes before reading the typed stage program.
    let prepare = |external| Pending::profile(fields, op, kind, program, source, external);
    let request = prepare(true)
        .or_else(|| prepare(false))
        .ok_or(ProfileResult::Memory)?;
    if stages && !request.program().is_some_and(Program::valid) {
        return Err(ProfileResult::Program);
    }
    let id = request.submit();
    if id == 0 {
        Err(ProfileResult::Unavailable)
    } else {
        Ok(id)
    }
}

impl Pending {
    pub(super) fn submit(self) -> u32 {
        use super::corrections_adapter as learning;
        use crate::job_adapter::payload as jobs;
        use Category::*;
        let Some(kind) = self.request().admission() else {
            return 0;
        };
        let Some(queue) = super::ports_adapter::Jobs::get() else {
            if kind == Temperature {
                learning::unavailable();
            }
            return 0;
        };
        let id = jobs::begin(if kind == Recipe { 5 } else { 6 });
        let time = jobs::now();
        if matches!(kind, Stop | Temperature) {
            if let Err(message) = learning::reserve(kind, id) {
                drop(self);
                jobs::error(id, message.to_bytes());
                return id;
            }
        }
        if let Err(rejected) = self.send(queue, id, time) {
            let error = c"shot storage job queue is full";
            drop(rejected);
            jobs::error(id, error.to_bytes());
            match kind {
                Stop => learning::stop(None, Some(error)),
                Temperature => learning::temperature(id, None, Some(error)),
                _ => (),
            }
        }
        id
    }
}
