//! Host comparison inputs. The firmware uses borrowed measurements
//! and typed controller methods throughout a turn.
use super::{
    Model, Settings,
    controller::{Controller, Detector, INVALID, Regulation, Scale, regulate},
};
use crate::snapshots::Measurements;
use core::mem::MaybeUninit;

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_handoff_observe(
    detector: Option<&mut Detector>,
    settings: Option<&Settings>,
    target: f32,
    after: u64,
    now: u64,
    pressure_seq: u32,
    pressure_at: u64,
    pressure: i32,
    pressure_fresh: bool,
    valid: bool,
    flow_valid: bool,
    seq: u32,
    received: u64,
    reported: i32,
    output: Option<&mut MaybeUninit<u64>>,
) -> bool {
    let (Some(d), Some(s)) = (detector, settings) else {
        return false;
    };
    let m = Measurements {
        pressure_sequence: pressure_seq,
        pressure_received_us: pressure_at,
        filtered_pressure_mbar: pressure,
        scale_valid: valid as u8,
        scale_flow_valid: flow_valid as u8,
        scale_sequence: seq,
        scale_received_us: received,
        reported_flow_cg_s: reported,
        ..Measurements::EMPTY
    };
    let Some(at) = d.observe(s, &m, target, after, now, pressure_fresh) else {
        return false;
    };
    if let Some(output) = output {
        output.write(at);
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_settings_default(out: Option<&mut MaybeUninit<Settings>>) {
    if let Some(out) = out {
        out.write(Settings::default());
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_settings_equal(
    a: Option<&Settings>,
    b: Option<&Settings>,
) -> bool {
    matches!((a,b),(Some(a),Some(b)) if a==b)
}

impl Controller {
    fn init(out: &mut MaybeUninit<Self>) -> &mut Self {
        unsafe {
            out.as_mut_ptr().write_bytes(0, 1);
            let f = out.assume_init_mut();
            f.initialize();
            f
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_controller_init(out: Option<&mut MaybeUninit<Controller>>) {
    if let Some(out) = out {
        Controller::init(out);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_controller_begin_shot(
    out: Option<&mut MaybeUninit<Controller>>,
    settings: Option<&Settings>,
    grams: f32,
    seconds: f32,
    base: u8,
) {
    let Some(out) = out else { return };
    let f = Controller::init(out);
    if let Some(settings) = settings {
        f.begin(settings, grams, seconds, base);
    } else {
        f.status(INVALID);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_controller_disable(flow: Option<&mut Controller>) {
    if let Some(f) = flow {
        f.disable();
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_controller_suspend_manual(
    flow: Option<&mut Controller>,
    current: u8,
) {
    if let Some(f) = flow {
        f.manual(current);
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_controller_handback(
    flow: Option<&mut Controller>,
    current: u8,
    at: u64,
) {
    if let Some(f) = flow {
        f.handback(current, at);
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_reset_qualification(flow: &mut Controller) {
    flow.reset();
}
#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_controller_learning_prediction_allowed(
    flow: Option<&Controller>,
    valid: bool,
    at: u64,
) -> bool {
    flow.is_some_and(|f| f.prediction_allowed(valid, at))
}
#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_controller_learning_flow_observe(
    flow: Option<&mut Controller>,
    valid: bool,
    seq: u32,
    at: u64,
    reported: i32,
    now: u64,
) {
    if let Some(f) = flow {
        f.qualify(
            &Scale {
                valid,
                flow_valid: valid,
                seq,
                at,
                reported,
                ..Scale::default()
            },
            now,
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_observe_scale(
    flow: &mut Controller,
    clock: &mut u64,
    epoch: u32,
    sample_epoch: u32,
    valid: bool,
    flow_valid: bool,
    generation: u32,
    seq: u32,
    at: u64,
    reported: i32,
    now: u64,
) -> bool {
    flow.observe_scale(
        clock,
        &Scale {
            epoch,
            sample_epoch,
            valid,
            flow_valid,
            generation,
            seq,
            at,
            reported,
        },
        now,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn coffee_pump_flow_controller_observe(
    flow: Option<&mut Controller>,
    active: bool,
    manual: bool,
    current: u8,
    _onset_valid: bool,
    _onset: u64,
    epoch: u32,
    _onset_epoch: u32,
    sample_epoch: u32,
    valid: bool,
    flow_valid: bool,
    generation: u32,
    seq: u32,
    at: u64,
    reported: i32,
    now: u64,
    out: Option<&mut MaybeUninit<u8>>,
    _shot_epoch: u32,
    pressure_fresh: bool,
    value: i32,
    model: Option<&Model>,
    pressure_seq: u32,
    received: u64,
    ramp: bool,
    accepted_valid: bool,
    accepted: u8,
    normal: bool,
    handoff: u64,
) -> bool {
    let (Some(f), Some(out)) = (flow, out) else {
        return false;
    };
    let m = Measurements {
        scale_flow_epoch: sample_epoch,
        scale_valid: valid as u8,
        scale_flow_valid: flow_valid as u8,
        scale_generation: generation,
        scale_sequence: seq,
        scale_received_us: at,
        reported_flow_cg_s: reported,
        filtered_pressure_mbar: value,
        pressure_sequence: pressure_seq,
        pressure_received_us: received,
        ..Measurements::EMPTY
    };
    let desired = regulate(
        f,
        &Regulation {
            active,
            manual,
            current,
            epoch,
            now,
            m: &m,
            pressure_fresh,
            model: model.unwrap_or(&Model::default()),
            ramp: ramp.then_some(handoff),
            acknowledged: accepted_valid.then_some(accepted),
            normal,
        },
    );
    out.write(desired);
    desired != current
}
