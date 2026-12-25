//! Shot-local pump learning. Pressure and drive use separate bounded
//! histories. All 21 candidate delays must admit an observation before
//! any QR accumulator changes.
#![forbid(unsafe_code)]
use super::{Error, Model, Settings};

use crate::math::{hypotf, logf};

const HOLD: u64 = 150_000;
const GAP: u64 = 300_000;
const LEARNING_PERIOD: u64 = 500_000;
const AVERAGING_LEAD: u64 = 500_000;
const DELAYS: usize = 21;

#[derive(Copy, Clone, Default)]
#[repr(C)]
pub struct Learning {
    pub(super) valid: u8,
    pub(super) independent: u32,
    pub(super) observations: u32,
    pub(super) shots: u32,
    pub(super) delay: u16,
    pub(super) exponent: f32,
    pub(super) coefficient: f32,
    pub(super) nn: f32,
    pub(super) nk: f32,
    pub(super) kk: f32,
    pub(super) evidence: [f32; DELAYS],
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(super) struct Fit {
    observations: u32,
    moments: [[f32; 6]; DELAYS],
}

#[repr(C)]
struct Prediction {
    at: u64,
    flow: f32,
    pressure: i32,
}

#[repr(C)]
struct Pressure {
    at: u64,
    pressure: i32,
    eligible: u8,
    blocked: u8,
}

#[repr(C)]
pub struct Learner {
    history: [Prediction; 64],
    pressures: [Pressure; 96],
    pub(super) candidate: Learning,
    pub(super) fit: Fit,
    next: u8,
    len: u8,
    pressure_next: u8,
    pressure_len: u8,
    last_history: u64,
    last_pressure: u64,
    last_observation: u64,
    last_update: u64,
    scale_seq: u32,
    pressure_seq: u32,
    generation: u32,
    epoch: u32,
    revision: u32,
    pub(super) updated: u8,
    valid: u8,
}

const _: () = {
    assert!(size_of::<Settings>() == 28);
    assert!(size_of::<Learning>() == 124);
    assert!(size_of::<Fit>() == 508);
    assert!(size_of::<Learner>() == 3256);
    assert!(core::mem::offset_of!(Learner, next) == 3192);
    assert!(core::mem::offset_of!(Learner, last_history) == 3200);
    assert!(size_of::<Error>() == 16);
};

impl Learning {
    pub(super) fn valid(&self) -> bool {
        if self.valid != 1
            || !(0.1..=10.0).contains(&self.exponent)
            || !(0.0..=2.0).contains(&self.coefficient)
            || self.delay > 5000
            || self.nn <= 0.0
            || self.nn > 100.0
            || self.kk <= 0.0
            || self.kk > 4.0
        {
            return false;
        }
        let det = self.nn * self.kk - self.nk * self.nk;
        det.is_finite()
            && det >= -0.00001
            && self.evidence.iter().all(|v| (-32.0..=0.0001).contains(v))
    }
    #[cfg(any(target_arch = "xtensa", feature = "pump-api-host"))]
    pub(super) fn revise(&mut self, old: &Settings, new: &Settings) {
        if !self.valid() {
            // Fixed-size numeric state. Drop stale statistics before installing
            // the prior for the new settings.
            *self = Self::default();
            self.configure(new);
            return;
        }
        if (old.exponent - new.exponent).abs() > 0.0001
            || (old.coefficient - new.coefficient).abs() > 0.0001
        {
            self.nn = 4.0;
            self.nk = 0.0;
            self.kk = 0.25;
        }
        if old.delay != new.delay {
            self.evidence = [0.0; DELAYS];
            self.observations = 0;
        }
        self.exponent = new.exponent;
        self.coefficient = new.coefficient;
        self.delay = new.delay;
    }

    pub(super) fn configure(&mut self, settings: &Settings) {
        self.valid = 1;
        self.delay = settings.delay;
        self.exponent = settings.exponent;
        self.coefficient = settings.coefficient;
        self.nn = 4.0;
        self.kk = 0.25;
    }
}

// A change on any of these axes invalidates both histories. The
// independently fitted, shot-local statistics survive an interruption.
#[derive(Clone, Copy)]
pub(super) struct Stream {
    pub(super) revision: u32,
    pub(super) generation: u32,
    pub(super) epoch: u32,
}

// Error tracking and learning must use the same sample and bounds.
#[derive(Clone, Copy)]
pub(super) struct Sample {
    pub(super) observed: f32,
    pub(super) received: u64,
    pub(super) minimum: u64,
    pub(super) limit: i32,
}

impl Learner {
    pub(super) fn reset(&mut self, stream: Stream, prior: Option<&Learning>, s: Option<&Settings>) {
        // Reset the owner's bounded history in place, never via a stack copy.
        self.clear_storage();
        if let Some(prior) = prior.filter(|p| p.valid()) {
            self.candidate = *prior;
        } else if let Some(s) = s {
            self.candidate.configure(s);
        }
        self.context(stream);
    }
}

impl Learner {
    fn context(
        &mut self,
        Stream {
            revision,
            generation,
            epoch,
        }: Stream,
    ) {
        self.revision = revision;
        self.generation = generation;
        self.epoch = epoch;
        self.valid = 1;
    }
    fn matches(
        &self,
        Stream {
            revision,
            generation,
            epoch,
        }: Stream,
    ) -> bool {
        self.valid != 0
            && self.revision == revision
            && self.generation == generation
            && self.epoch == epoch
    }
    pub(super) fn clear(&mut self, stream: Stream) {
        // Keep the candidate and all per-shot QR statistics in place.
        self.next = 0;
        self.len = 0;
        self.pressure_next = 0;
        self.pressure_len = 0;
        self.last_history = 0;
        self.last_pressure = 0;
        self.last_observation = 0;
        self.last_update = 0;
        self.scale_seq = 0;
        self.pressure_seq = 0;
        self.context(stream);
    }
}

fn interrupted(at: u64, previous: u64) -> bool {
    previous != 0 && (at <= previous || at - previous > 500_000)
}

impl Learner {
    pub(super) fn record(
        &mut self,
        stream: Stream,
        flow: f32,
        pressure: i32,
        at: u64,
        seq: u32,
        valid: bool,
        ramp: bool,
        excluded: bool,
    ) -> bool {
        if !valid || at == 0 || !flow.is_finite() || flow < 0.0 || pressure < 0 {
            self.clear(stream);
            return false;
        }
        let same = self.matches(stream);
        if same && ((seq != 0 && seq == self.pressure_seq) || at == self.last_pressure) {
            return false;
        }
        if !same || interrupted(at, self.last_pressure) {
            self.clear(stream);
        }
        if seq != 0 {
            self.pressure_seq = seq;
        }
        self.last_pressure = at;
        let Some(slot) = self.pressures.get_mut(self.pressure_next as usize) else {
            return false;
        };
        slot.at = at;
        slot.pressure = pressure;
        slot.eligible = ramp as u8;
        slot.blocked = excluded as u8;
        self.pressure_next = (self.pressure_next + 1) % 96;
        if self.pressure_len < 96 {
            self.pressure_len += 1;
        }
        if !ramp
            || excluded
            || (self.last_history != 0 && at.wrapping_sub(self.last_history) < 100_000)
        {
            return false;
        }
        let Some(slot) = self.history.get_mut(self.next as usize) else {
            return false;
        };
        *slot = Prediction { at, flow, pressure };
        self.next = (self.next + 1) % 64;
        if self.len < 64 {
            self.len += 1;
        }
        self.last_history = at;
        true
    }
}

// Iterate oldest to newest without copying either ring onto the caller's stack.
fn samples<T, const N: usize>(ring: &[T; N], next: u8, len: u8) -> impl Iterator<Item = &T> {
    let count = (len as usize).min(N);
    let first = next as usize + N - count;
    (0..count).map(move |i| &ring[(first + i) % N])
}

trait Timed {
    fn at(&self) -> u64;
}
impl Timed for Prediction {
    fn at(&self) -> u64 {
        self.at
    }
}
impl Timed for Pressure {
    fn at(&self) -> u64 {
        self.at
    }
}

fn bracket<'a, T: Timed + 'a>(
    samples: impl Iterator<Item = &'a T>,
    at: u64,
) -> Option<(&'a T, Option<&'a T>)> {
    let mut before = None;
    let mut after = None;
    for sample in samples {
        if sample.at() <= at {
            before = Some(sample);
        }
        if sample.at() >= at {
            after = Some(sample);
            break;
        }
    }
    Some((before?, after))
}

impl Pressure {
    fn eligible(&self) -> bool {
        self.eligible != 0 && self.blocked == 0
    }
}

#[derive(Default)]
pub(super) struct Lookup {
    pub(super) flow: Option<f32>,
    pub(super) pressure: Option<f32>,
    pub(super) valid: bool,
}

impl Learner {
    fn pressure_samples(&self) -> impl Iterator<Item = &Pressure> {
        samples(&self.pressures, self.pressure_next, self.pressure_len)
    }
    fn eligible(&self, at: u64) -> bool {
        let Some((before, after)) = bracket(self.pressure_samples(), at) else {
            return false;
        };
        before.eligible() && after.is_none_or(Pressure::eligible)
    }
    pub(super) fn pressure(&self, at: u64) -> Option<f32> {
        let (before, after) = bracket(self.pressure_samples(), at)?;
        let value = before.pressure as f32;
        let Some(after) = after else {
            return (at - before.at <= HOLD).then_some(value);
        };
        let span = after.at - before.at;
        if span == 0 {
            return Some(value);
        }
        if span > GAP {
            return None;
        }
        let fraction = (at - before.at) as f32 / span as f32;
        Some(value + fraction * after.pressure.wrapping_sub(before.pressure) as f32)
    }

    pub(super) fn clear_window(&self, from: u64, to: u64, limit: i32) -> bool {
        if from > to || !self.eligible(from) || !self.eligible(to) {
            return false;
        }
        let (Some(a), Some(b)) = (self.pressure(from), self.pressure(to)) else {
            return false;
        };
        if limit > 0 && (a >= limit as f32 || b >= limit as f32) {
            return false;
        }
        let mut previous: Option<u64> = None;
        for p in self.pressure_samples() {
            if previous
                .is_some_and(|last| p.at > from && last < to && p.at.wrapping_sub(last) > GAP)
            {
                return false;
            }
            previous = Some(p.at);
            if (from..=to).contains(&p.at) && (!p.eligible() || (limit > 0 && p.pressure >= limit))
            {
                return false;
            }
        }
        true
    }

    pub(super) fn lookup(&self, at: u64) -> Lookup {
        let Some((before, after)) = bracket(samples(&self.history, self.next, self.len), at) else {
            return Lookup::default();
        };
        let Some(after) = after else {
            if at - before.at > HOLD {
                return Lookup::default();
            }
            let pressure = self.pressure(at);
            return Lookup {
                flow: Some(before.flow),
                pressure,
                valid: pressure.is_some() && self.clear_window(before.at, at, 0),
            };
        };
        let span = after.at - before.at;
        if span == 0 {
            return Lookup {
                flow: Some(before.flow),
                pressure: Some(before.pressure as f32),
                valid: self.clear_window(at, at, 0),
            };
        }
        if span > GAP || !self.clear_window(before.at, after.at, 0) {
            return Lookup::default();
        }
        let fraction = (at - before.at) as f32 / span as f32;
        Lookup {
            flow: Some(before.flow + fraction * (after.flow - before.flow)),
            pressure: Some(
                before.pressure as f32
                    + fraction * after.pressure.wrapping_sub(before.pressure) as f32,
            ),
            valid: true,
        }
    }

    fn delayed(&self, received: u64, delay: u64, minimum: u64, limit: i32) -> Option<(f32, f32)> {
        let source = received.checked_sub(delay)?;
        if source < minimum
            || !self.clear_window(source.checked_sub(AVERAGING_LEAD)?, received, limit)
        {
            return None;
        }
        let data = self.lookup(source);
        if !data.valid {
            return None;
        }
        Some((data.flow?, data.pressure?))
    }
}

impl Error {
    pub(super) fn observe(
        &mut self,
        l: &Learner,
        m: &Model,
        s: &Settings,
        prior: Option<&Learning>,
        Sample {
            observed,
            received,
            minimum,
            limit,
        }: Sample,
    ) -> bool {
        if !observed.is_finite()
            || observed <= 0.05
            || observed > 10.0
            || received == 0
            || (self.received != 0 && received.saturating_sub(self.received) < LEARNING_PERIOD)
        {
            return false;
        }
        let Some((free, pressure)) = l.delayed(received, u64::from(s.delay) * 1000, minimum, limit)
        else {
            return false;
        };
        let maximum = m.flow_at(100.0);
        if free <= 0.0 || !maximum.is_finite() || maximum <= 0.0 {
            return false;
        }
        let x = logf(free / maximum);
        let z = -pressure / 1000.0;
        let obs = logf(observed / maximum) - (s.exponent * x + s.coefficient * z);
        let noise = s.noise * s.noise;
        let mut variance = 0.15 * 0.15;
        if self.received == 0 {
            if let Some(p) = prior.filter(|p| p.valid != 0) {
                let cov = x * x * p.nn + 2.0 * x * z * p.nk + z * z * p.kk;
                if cov > 0.0 {
                    variance += cov;
                }
            }
        } else {
            variance =
                self.variance + 0.05 * 0.05 * ((received - self.received) as f32 / 1_000_000.0);
        }
        if !obs.is_finite()
            || !variance.is_finite()
            || !noise.is_finite()
            || variance <= 0.0
            || noise <= 0.0
        {
            return false;
        }
        let gain = variance / (variance + noise);
        self.log_ratio += gain * (obs - self.log_ratio);
        self.variance = (noise / (variance + noise)) * variance;
        self.received = received;
        true
    }
}
// Keep the triangular factor in its packed order. A Givens rotation
// eliminates one coordinate of the new row without allocating a matrix.
fn rotate(diagonal: &mut f32, incoming: f32) -> Option<(f32, f32)> {
    let norm = hypotf(*diagonal, incoming);
    if norm == 0.0 {
        return None;
    }
    let cos = *diagonal / norm;
    *diagonal = norm;
    Some((cos, incoming / norm))
}

fn project((cos, sin): (f32, f32), entry: &mut f32, incoming: &mut f32) {
    let previous = *entry;
    *entry = cos * previous + sin * *incoming;
    *incoming = -sin * previous + cos * *incoming;
}

fn accumulate([aa, ab, ay, bb, by, yy]: &mut [f32; 6], x: f32, mut z: f32, mut y: f32) {
    if let Some(first) = rotate(aa, x) {
        project(first, ab, &mut z);
        project(first, ay, &mut y);
    }
    if let Some(second) = rotate(bb, z) {
        project(second, by, &mut y);
    }
    let _ = rotate(yy, y);
}

impl Learner {
    pub(super) fn update(
        &mut self,
        stream: Stream,
        s: &Settings,
        Sample {
            observed,
            received,
            minimum,
            limit,
        }: Sample,
        maximum: f32,
        seq: u32,
        valid: bool,
        manual: bool,
    ) -> bool {
        if !s.valid()
            || !valid
            || manual
            || received == 0
            || seq == 0
            || !(0.0..=10.0).contains(&observed)
        {
            return false;
        }
        if !self.matches(stream) || interrupted(received, self.last_observation) {
            self.clear(stream);
        }
        if seq == self.scale_seq {
            return false;
        }
        self.scale_seq = seq;
        self.last_observation = received;
        if observed <= 0.05
            || !maximum.is_finite()
            || maximum <= 0.0
            || (self.last_update != 0
                && received.saturating_sub(self.last_update) < LEARNING_PERIOD)
        {
            return false;
        }
        let y = logf(observed / maximum);
        let variance = s.noise * s.noise;
        if !y.is_finite() || !variance.is_finite() || variance <= 0.0 {
            return false;
        }
        // Gate the whole row set before touching any factor. This is the only
        // scratch buffer. The larger rolling histories stay in caller storage.
        let mut delayed = [(0.0, 0.0); DELAYS];
        for (index, row) in delayed.iter_mut().enumerate() {
            let Some((flow, pressure)) =
                self.delayed(received, index as u64 * 250_000, minimum, limit)
            else {
                return false;
            };
            if flow <= 0.0 || flow > maximum || pressure < 0.0 {
                return false;
            }
            let x = logf(flow / maximum);
            let z = -pressure / 1000.0;
            if !x.is_finite() || !z.is_finite() {
                return false;
            }
            *row = (x, z);
        }
        for (factor, &(x, z)) in self.fit.moments.iter_mut().zip(&delayed) {
            accumulate(factor, x, z, y);
        }
        self.fit.observations = self.fit.observations.wrapping_add(1);
        self.candidate.observations = self.candidate.observations.saturating_add(1);
        self.candidate.independent = self.candidate.independent.saturating_add(1);
        self.last_update = received;
        self.updated = 1;
        true
    }
}

impl Learner {
    pub(super) fn promote(&self) -> Option<Learning> {
        if self.updated == 0 || !self.candidate.valid() {
            return None;
        }
        let mut promoted = self.candidate;
        promoted.shots = promoted.shots.saturating_add(1);
        Some(promoted)
    }
}
