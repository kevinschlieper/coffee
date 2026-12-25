//! C shape of the host learning comparisons. The learner owns its
//! rings and sees one revision, generation and scale epoch for both sensors.
use super::{
    Error, Model, Settings,
    learn::{Learner, Learning, Sample, Stream},
};
use core::mem::MaybeUninit;

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_learning_state_valid(s: Option<&Learning>) -> bool {
    s.is_some_and(Learning::valid)
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_learning_state_default(
    s: Option<&Settings>,
    out: Option<&mut MaybeUninit<Learning>>,
) {
    if let (Some(s), Some(out)) = (s, out) {
        // Both learning buffers contain only numbers and arrays of numbers.
        let prior = unsafe {
            out.as_mut_ptr().write_bytes(0, 1);
            out.assume_init_mut()
        };
        prior.configure(s);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_learner_reset(
    out: Option<&mut MaybeUninit<Learner>>,
    revision: u32,
    generation: u32,
    epoch: u32,
    prior: Option<&Learning>,
    s: Option<&Settings>,
) {
    let Some(out) = out else { return };
    let learner = unsafe {
        out.as_mut_ptr().write_bytes(0, 1);
        out.assume_init_mut()
    };
    learner.reset(
        Stream {
            revision,
            generation,
            epoch,
        },
        prior,
        s,
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_learner_clear_history(
    l: Option<&mut Learner>,
    revision: u32,
    generation: u32,
    epoch: u32,
) {
    if let Some(l) = l {
        l.clear(Stream {
            revision,
            generation,
            epoch,
        });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_pressure_at(
    l: Option<&Learner>,
    at: u64,
    out: Option<&mut MaybeUninit<f32>>,
) -> bool {
    let (Some(out), Some(value)) = (out, l.and_then(|l| l.pressure(at))) else {
        return false;
    };
    out.write(value);
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_pressure_window_clear(
    l: Option<&Learner>,
    from: u64,
    to: u64,
    limit: i32,
) -> bool {
    l.is_some_and(|l| l.clear_window(from, to, limit))
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_history_at(
    l: Option<&Learner>,
    at: u64,
    flow: Option<&mut MaybeUninit<f32>>,
    pressure: Option<&mut MaybeUninit<f32>>,
) -> bool {
    let (Some(l), Some(flow), Some(pressure)) = (l, flow, pressure) else {
        return false;
    };
    // Keep the original partial output contract for a blocked window.
    let result = l.lookup(at);
    if let Some(value) = result.flow {
        flow.write(value);
    }
    if let Some(value) = result.pressure {
        pressure.write(value);
    }
    result.valid
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_learner_promote(
    learner: Option<&Learner>,
    settings: Option<&Settings>,
    out: Option<&mut MaybeUninit<Learning>>,
) -> bool {
    let (Some(l), Some(_), Some(out)) = (learner, settings, out) else {
        return false;
    };
    let Some(promoted) = l.promote() else {
        return false;
    };
    out.write(promoted);
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_learner_record_prediction(
    l: Option<&mut Learner>,
    flow: f32,
    pressure: i32,
    at: u64,
    seq: u32,
    revision: u32,
    generation: u32,
    epoch: u32,
    valid: bool,
    ramp: bool,
    excluded: bool,
) -> bool {
    let Some(l) = l else { return false };
    l.record(
        Stream {
            revision,
            generation,
            epoch,
        },
        flow,
        pressure,
        at,
        seq,
        valid,
        ramp,
        excluded,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_error_observe(
    error: Option<&mut Error>,
    history: Option<&Learner>,
    model: Option<&Model>,
    settings: Option<&Settings>,
    prior: Option<&Learning>,
    observed: f32,
    received: u64,
    minimum: u64,
    limit: i32,
) -> bool {
    let (Some(e), Some(l), Some(m), Some(s)) = (error, history, model, settings) else {
        return false;
    };
    e.observe(
        l,
        m,
        s,
        prior,
        Sample {
            observed,
            received,
            minimum,
            limit,
        },
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_learner_update(
    learner: Option<&mut Learner>,
    settings: Option<&Settings>,
    observed: f32,
    received: u64,
    minimum: u64,
    limit: i32,
    maximum: f32,
    revision: u32,
    generation: u32,
    epoch: u32,
    seq: u32,
    valid: bool,
    manual: bool,
) -> bool {
    let (Some(l), Some(s)) = (learner, settings) else {
        return false;
    };
    l.update(
        Stream {
            revision,
            generation,
            epoch,
        },
        s,
        Sample {
            observed,
            received,
            minimum,
            limit,
        },
        maximum,
        seq,
        valid,
        manual,
    )
}
